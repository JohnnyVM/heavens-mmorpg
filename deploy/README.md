# Production deployment

Each push to `main` tags the pushed commit, starting at `v0.1.0` and incrementing
the patch number for each new commit at the tip of `main`. The workflow publishes
one GHCR image under both the version and commit SHA tags, then deploys its
digest over SSH. The Git tag is created before the build, so rerunning a failed
deployment reuses the same version.

PR verification is separate. Protect `main` with the `verify` and `docker`
checks. The production environment must allow deployments from `main`.

The server uses the `heaven` account and rootless Podman. Its
`~/.config/heavens/server.env` must contain
`HEAVENS_PUBLIC_ORIGIN=https://heaven-mmorpg.duckdns.org`. Optional
`HEAVENS_OBSERVER_TOKEN` and `HEAVENS_SUPERUSER_TOKEN` belong in that file,
which should be readable only by `heaven`. Configure the user's systemd
`podman-restart.service` and linger so containers with the `always` restart
policy start after reboot.

The GHCR package must be public, or the `heaven` user must log in to GHCR with
a credential permitted to read it. New packages are private by default: after
the first build, change the package visibility to public and rerun the failed
deployment, or configure persistent Podman registry credentials before it runs.
See [GitHub's container registry documentation](https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry).

GitHub Actions needs the `DEPLOY_SSH_KEY` and `DEPLOY_KNOWN_HOSTS` secrets.
The key must authorize SSH as `heaven`; known hosts must contain the verified
host key for `guadalbackup.duckdns.org`. The workflow uses the protected
`production` environment, so secrets may be repository or environment secrets.

Nginx terminates HTTPS and forwards HTTP and WebSocket traffic to the
loopback-only Podman port. `nginx.conf` records the production virtual host.
Certbot uses `/var/www/heavens-acme` for HTTP validation; its renewal hook must
reload Nginx. The container is replaced only after the new image is pulled.
If readiness fails, deployment attempts to restore the previous local image.
Every restart disconnects players and clears the in-memory worlds.
