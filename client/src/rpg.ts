import type { Class, EntityState, Gear, Snapshot } from './protocol';

export const attributes = ['strength', 'agility', 'vitality', 'intelligence', 'dexterity'] as const;
const skills: Record<Class, string> = {
    novice: 'Choose a class at level 5 in the safe area.',
    warrior: '+20 HP and +2 physical defense.',
    archer: '+5 stamina recovery per second.',
    mage: 'Fire Bolt · Draw a triangle with the book or wand equipped.',
    cleric: 'Greater Mend · Draw a heart to heal an aimed party member or yourself.',
};
export const gearNames: Record<Gear, string> = {
    book: 'Crystal book', bow: 'Basic bow', longbow: 'Longbow', wand: 'Mage wand', dagger: 'Dagger', sword: 'Sword', mace: 'Mace', armor: 'Body armor',
};
const title = (name: string) => name[0].toUpperCase() + name.slice(1);
const element = (id: string) => document.getElementById(id)!;

function row(parent: HTMLElement, label: string, value: string, action?: () => void) {
    const line = document.createElement('div');
    line.className = 'rpg-row';
    const text = document.createElement('span');
    text.textContent = label;
    line.append(text);
    if (action) {
        const button = document.createElement('button');
        button.textContent = value;
        button.onclick = action;
        line.append(button);
    } else {
        const number = document.createElement('span');
        number.textContent = value;
        line.append(number);
    }
    parent.append(line);
}

function paragraph(parent: HTMLElement, text: string) {
    const p = document.createElement('p');
    p.textContent = text;
    parent.append(p);
}

export class RpgMenu {
    private readonly character = element('character');
    private readonly inventory = element('inventory');
    private readonly party = element('party');
    private readonly confirm = element('confirm') as HTMLDialogElement;
    private key = '';

    constructor(private readonly send: (name: string, args: object) => void) {
        element('character-tab').onclick = () => this.select(false);
        element('inventory-tab').onclick = () => this.select(true);
        element('cancel').onclick = () => this.confirm.close();
        this.select(false);
    }

    select(inventory: boolean) {
        this.character.hidden = inventory;
        this.inventory.hidden = !inventory;
        element('character-tab').setAttribute('aria-pressed', String(!inventory));
        element('inventory-tab').setAttribute('aria-pressed', String(inventory));
    }

    close() {
        this.confirm.close();
        this.key = '';
    }

    clear() {
        this.close();
        element('rpg').hidden = true;
    }

    private ask(text: string, command: string, args: object) {
        element('confirm-text').textContent = text;
        element('confirm-action').onclick = () => {
            this.confirm.close();
            this.send(command, args);
        };
        this.confirm.showModal();
    }

    update(player: EntityState, frame: Snapshot) {
        const { character, derived, stats, level, safe_zone } = player;
        element('rpg').hidden = !character;
        if (!character || !derived) return;
        const { equipment, change, party, points } = character;
        const progress = element('swap-progress') as HTMLProgressElement;
        element('swap').hidden = !change;
        if (change) {
            progress.max = change.total;
            progress.value = change.total - change.remaining;
        }
        const members = party.map(id => frame.entities.find(entity => entity.id === id)?.alias ?? '#' + id + ' · Away');
        const key = JSON.stringify([player.id, { ...character, change: !!change }, stats, level, safe_zone, members, player.hp > 0]);
        if (key === this.key) return;
        this.key = key;
        this.character.replaceChildren();
        const xp = character.next_xp === null ? 'Maximum level' : character.xp + ' / ' + character.next_xp + ' XP';
        row(this.character, title(character.class) + ' · Level ' + level, xp);
        paragraph(this.character, skills[character.class]);
        const canSpend = safe_zone && player.hp > 0 && !change;
        if (level >= 5 && character.class === 'novice') {
            for (const name of ['warrior', 'archer', 'mage', 'cleric'] as const) {
                row(this.character, title(name), canSpend ? 'Choose' : 'Safe plaza', canSpend ? () =>
                    this.ask('Become a ' + title(name) + ' for this session? Your spent points carry over.',
                        '/class', { class: name }) : undefined);
            }
        }
        paragraph(this.character, points + ' attribute points' + (points && !safe_zone ? ' · Spend in the safe area' : ''));
        for (const attribute of attributes) {
            const value = stats[attribute];
            row(this.character, title(attribute) + ' · ' + value, points && canSpend ? '+1' : '',
                points && canSpend ? () => this.ask('Spend one point on ' + title(attribute) + '?',
                    '/spend', { attribute }) : undefined);
        }
        const details = document.createElement('details');
        const summary = document.createElement('summary');
        summary.textContent = 'Derived stats';
        details.append(summary);
        for (const [label, value] of Object.entries(derived)) {
            row(details, title(label.replaceAll('_', ' ')), String(Number(value.toFixed(3))));
        }
        this.character.append(details);
        this.inventory.replaceChildren();
        paragraph(this.inventory, character.gold + ' gold');
        const { left, right, armor } = equipment;
        if (left && left === right) {
            row(this.inventory, 'Both hands', gearNames[left]);
        } else {
            row(this.inventory, 'Left hand', left ? gearNames[left] : 'Empty');
            row(this.inventory, 'Right hand', right ? gearNames[right] : 'Empty');
        }
        row(this.inventory, 'Body', armor ? gearNames[armor] : 'Empty');
        paragraph(this.inventory, 'Carried items');
        for (const item of character.inventory) {
            const equipped = Object.values(equipment).includes(item);
            row(this.inventory, gearNames[item], change ? 'Changing gear' : equipped ? 'Unequip' : 'Equip',
                change || !player.hp ? undefined : () => this.send('/equip', { item, equip: !equipped }));
        }
        if (character.inventory.includes('book')) {
            const book = document.createElement('details');
            const cover = document.createElement('summary');
            cover.textContent = 'Open crystal book';
            book.append(cover);
            paragraph(book, 'Equip the crystal book in both hands and stand still. Draw a spell with right click or use the attack zone on touch. Release to cast.');
            row(book, '↑ Bolt · Electric', '25 mana');
            row(book, 'V Mend · Heal yourself', '20 mana');
            this.inventory.append(book);
        }
        this.party.replaceChildren();
        if (members.length) {
            paragraph(this.party, 'Party · ' + members.join(', '));
            row(this.party, 'Shared XP and gold within 20 m', 'Leave', () => this.send('/party', { action: 'leave' }));
        }
    }
}
