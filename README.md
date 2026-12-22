KZ Randomizer

Will create a randomized KZ map that should be completable under normal CS settings.  There will be multiple inputs and 1 output, to create a random, but repeatable, kz map.  Success will be a .BSP file created according to the various inputs.

Avoid AI slop?  the jump generators have some generative AI in them.

The map will have 16 CT spawn points along with the usual start/stop timer.

        
Public Beta:
- [ ] Timers
  - [ ] CS 1.6
  - [ ] CS 2
- [ ] CS2 KZ
- [ ] Map Generation
  - [ ] Some sort of strafing required
  - [ ] Maze
  - [ ] Column
  - [ ] Levels with a tp trigger, so players can't skip
  - [ ] Generators select game type they can create, default all?
- [ ] Practice Rooms
  - [ ] Long Jumps
  - [ ] Strafing
  - [ ] Ladder
- [ ] Info In Start Room
- [ ] Game Type is Enum
- [ ] Code Cleanup
  - [ ] get rid of pub(crate)?
  - [ ] separate out map il and compilers, the map generators into different crates?
- [ ] Jump Generators have specific Game types allowed
- [ ] UI should be full featured
  - [ ] include example prompt
- [ ] Clear Steps
  - [ ] Generate Map IL
  - [ ] Build Target

V2:
- [ ] Difficulty setting
- [ ] CSS
  - [ ] Compiler Step
  - [ ] Timer
  - [ ] Jump Rules
- [ ] CS2 Vanilla


TODO:
    Figure out what random procedure to use
    include seed/settings in map, maybe about room
    use temporary directories for the build, and clean them up
    add an enum for game type

    Maybe a custom     
    Asthetics:
        Maybe custom WAD?
        would same work for CS2/CSS?
        this will be used for textures and such, and should not impact the blocks that appear in game.
        {
            SkyTexture
            WallTexture
            FloorTexture
            JumpTexture
        }
        figure this out exactly
    

