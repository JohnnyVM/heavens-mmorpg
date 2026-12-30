use crate::{
    command::{validate_name, Command, InstanceAction, InstanceArgs, Privilege, Result, WorldArgs},
    network,
    runtime::Runtime,
    world::{Controller, Definition, Instance, WorldActors},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{Arc, RwLock},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorldDefinition {
    entry: String,
    instances: BTreeMap<String, String>,
}

#[derive(Default)]
pub struct World {
    pub entry: Option<String>,
    pub instances: BTreeMap<String, Runtime>,
    pub instance_added: tokio::sync::watch::Sender<()>,
    pub maps: BTreeMap<String, Arc<MapFiles>>,
    portal: bool,
    actors: WorldActors,
}

pub struct MapFiles {
    pub json: Vec<u8>,
    pub glb: Vec<u8>,
}

async fn read(path: &str) -> Result<Vec<u8>> {
    tokio::fs::read(path)
        .await
        .map_err(|e| format!("{path}: {e}"))
}

async fn resource<T: serde::de::DeserializeOwned>(category: &str, name: &str) -> Result<T> {
    validate_name(name)?;
    let path = format!("resources/{category}/{name}.json");
    serde_json::from_slice(&read(&path).await?).map_err(|e| format!("{path}: {e}"))
}

impl World {
    fn prepare(&self, alias: &str, definition: &Definition) -> Result<Option<Arc<MapFiles>>> {
        validate_name(alias)?;
        validate_name(&definition.map)?;
        if self.instances.contains_key(alias) {
            return Err("duplicate instance alias".into());
        }
        Ok(self.maps.get(&definition.map).cloned())
    }

    async fn build_instance(
        alias: &str,
        definition: Definition,
        cached: Option<Arc<MapFiles>>,
        actors: WorldActors,
    ) -> Result<(Runtime, Arc<MapFiles>)> {
        let files = if let Some(files) = cached {
            files
        } else {
            let path = format!("resources/maps/{0}/{0}", definition.map);
            Arc::new(MapFiles {
                json: read(&format!("{path}.json")).await?,
                glb: read(&format!("{path}.glb")).await?,
            })
        };
        let instance = Instance::with_actors(definition, &files.json, actors)?;
        Ok((Runtime::start(alias.into(), instance), files))
    }
    fn insert(&mut self, alias: String, runtime: Runtime, files: Arc<MapFiles>) {
        let map = runtime.frames.borrow().snapshot.map_id.clone();
        self.maps.insert(map, files);
        self.instances.insert(alias, runtime);
        self.instance_added.send_replace(());
    }
}

#[derive(Default)]
pub struct Server {
    worlds: BTreeMap<String, Arc<RwLock<World>>>,
}

impl Server {
    fn world(&self, alias: &str) -> Result<&Arc<RwLock<World>>> {
        self.worlds
            .get(alias)
            .ok_or_else(|| format!("unknown world {alias}"))
    }

    async fn load(&mut self, args: WorldArgs) -> Result<Value> {
        validate_name(&args.alias)?;
        if self.worlds.contains_key(&args.alias) {
            return Err("duplicate world alias".into());
        }
        let mut world = World::default();
        if let Some(name) = args.resource {
            let definition: WorldDefinition = resource("worlds", &name).await?;
            for (alias, name) in definition.instances {
                let definition = resource("instances", &name).await?;
                let cached = world.prepare(&alias, &definition)?;
                let (runtime, files) =
                    World::build_instance(&alias, definition, cached, world.actors.clone()).await?;
                world.insert(alias, runtime, files);
            }
            if !world.instances.contains_key(&definition.entry) {
                return Err("unknown entry instance".into());
            }
            world.entry = Some(definition.entry);
        }
        let count = world.instances.len();
        self.worlds
            .insert(args.alias.clone(), Arc::new(RwLock::new(world)));
        Ok(json!({"world":args.alias,"instances":count}))
    }

    async fn instances(&self, args: InstanceArgs) -> Result<Value> {
        match args.args {
            InstanceAction::List => {
                if args.alias.is_some()
                    || args.map.is_some()
                    || args.spawn.is_some()
                    || args.entry.is_some()
                {
                    return Err("list accepts only world".into());
                }
                if let Some(alias) = &args.world {
                    self.world(alias)?;
                }
                let mut list = Vec::new();
                for (name, world) in &self.worlds {
                    if args.world.as_ref().is_some_and(|alias| alias != name) {
                        continue;
                    }
                    let world = world.read().unwrap();
                    for (alias, runtime) in &world.instances {
                        let frame = runtime.frames.borrow();
                        let s = &frame.snapshot;
                        list.push(json!({"world":name,"instance":alias,"map":s.map_id,"tick":s.tick,"paused":s.paused,
                            "entry":world.entry.as_ref()==Some(alias),"elements":s.entities.len()}));
                    }
                }
                Ok(json!(list))
            }
            InstanceAction::Create => {
                let name = args.world.ok_or("world required")?;
                let world = self.world(&name)?;
                let alias = args.alias.ok_or("instance alias required")?;
                let definition = Definition {
                    map: args.map.ok_or("map required")?,
                    spawn: args.spawn.ok_or("spawn required")?,
                    elements: vec![],

                    physics_loadout: false,
                };
                let (cached, actors) = {
                    let current = world.read().unwrap();
                    if args.entry == Some(true) && current.portal {
                        return Err("portal already running".into());
                    }
                    (
                        current.prepare(&alias, &definition)?,
                        current.actors.clone(),
                    )
                };
                let (runtime, files) =
                    World::build_instance(&alias, definition, cached, actors).await?;
                let mut world = world.write().unwrap();
                if args.entry == Some(true) || world.entry.is_none() {
                    world.entry = Some(alias.clone());
                }
                world.insert(alias.clone(), runtime, files);
                Ok(json!({"world":name,"instance":alias}))
            }
        }
    }

    pub async fn execute(&mut self, line: &str) -> Result<Value> {
        let command = Command::parse(line, Privilege::Operator)?;
        match command {
            Command::Help(_) => Ok(json!(Command::help(Privilege::Operator))),
            Command::World(args) => self.load(args).await,
            Command::Instance(args) => self.instances(args).await,
            Command::Portal(args) => {
                let world = self.world(&args.world)?;
                {
                    let state = world.read().unwrap();
                    if state.portal {
                        return Err("portal already running".into());
                    }
                    if state.entry.is_none() {
                        return Err("entry instance required".into());
                    }
                }
                let address = network::portal(args.world.clone(), world.clone(), args.port).await?;
                world.write().unwrap().portal = true;
                Ok(json!({"world":args.world,"portal":format!("http://{address}")}))
            }
            _ => {
                let scope = command.scope().ok_or("instance required")?;
                let world = self.world(scope.world.as_deref().ok_or("world required")?)?;
                let runtime = world
                    .read()
                    .unwrap()
                    .instances
                    .get(scope.instance.as_deref().ok_or("instance required")?)
                    .cloned()
                    .ok_or("unknown instance")?;
                runtime.execute(command, Controller::Script).await
            }
        }
    }
}
