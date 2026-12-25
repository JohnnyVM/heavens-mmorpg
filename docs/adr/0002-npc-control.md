# NPC abilities are independent of control

The same encounter must work with a browser user or a script. Both issue the same gameplay commands to an NPC, whose type determines its abilities. Exclusive control prevents conflicting inputs, and a takeover clears pending commands so the previous controller cannot affect the next tick.
