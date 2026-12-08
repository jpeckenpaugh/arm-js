# World Maker port intake

Use Lokarta: World Maker on the appliance menu and reserve lokarta-world-maker as the contract name. The existing lokarta registry entry runs Crow's Curse. Start live testing with title, new game, town and forest, then extend that path to the full RPG loop. Use generated Rust tables, seeded turns, action buttons, a 100x30 plain-text frame and in-memory snapshots for the first release.

The reference data packs contain three scenes (title, town, forest), three venues (shop, hall, inn), four consumables, three opponents, two spells and two menus. Presentation uses 29 objects, three NPCs, 15 NPC parts and 51 color entries. The remaining packs define global commands and battle text. Inventory, spellbook, combat target selection and stat allocation also need interactive states.

The baseline Python unittest run executed eight tests. Six passed. Both router tests failed during setup because the fixture omits RouterContext.objects. The appliance registry currently contains eight games. First browser acceptance requires a built ARM guest, selection of the new title through the appliance menu and a verified title-to-town transition using the displayed actions.

The reference checkout has no LICENSE file. Jarad confirmed ownership and granted permission for the requested appliance port and browser build on 2026-12-08.
