KZ Randomizer

Will create a randomized KZ map that should be completable under normal CS settings.  There will be multiple inputs and 1 output, to create a random, but repeatable, kz map.  Success will be a .BSP file created according to the various inputs.

Avoid AI slop?  the jump generators have some generative AI in them.

The map will have 16 CT spawn points along with the usual start/stop timer.

        
Public Beta:
- [X] Timers
  - [X] CS 1.6
- [ ] CS2 KZ
- [X] Version is included in bin somehow
- [X] Use Temporary Directory with cleanup
- [ ] Map Generation
  - [ ] Some sort of strafing required
  - [ ] Maze
  - [ ] Column
  - [X] Levels with a tp trigger, so players can't skip
  - [X] Generators select game type they can create, default all?
- [ ] Practice Rooms
  - [X] Long Jumps
  - [X] Strafing
  - [ ] Ladder
- [X] Info In Start Room
- [X] Game Type is Enum
- [ ] Code Cleanup
  - [X] get rid of pub(crate)?
  - [X] separate out map il and compilers, the map generators into different crates?
  - [ ] Code Inspection?
- [X] UI should be full featured
  - [X] include example prompt
- [X] Well defined steps in the process
  - [X] Generate Map IL
  - [X] Build Target

V2:
- [ ] Difficulty setting
- [ ] CSS
  - [ ] Compiler Step
  - [ ] Timer
  - [ ] Jump Rules
- [ ] CS2 Vanilla
  - [ ] Timer


TODO:
    Figure out what random procedure to use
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
    

