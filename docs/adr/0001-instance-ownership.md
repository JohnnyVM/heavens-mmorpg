# Each instance owns its simulation and clock

Two instances can use the same map while running different encounters at different speeds. Each instance owns its clock and elements so a test can pause or advance one encounter while players in another continue playing. The saved element list and the create command share placement rules so either can produce the same initial encounter.
