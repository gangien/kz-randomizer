KZ Randomizer

Will create a randomized KZ map that should be completable under normal CS settings.  There will be multiple inputs and 1 output, to create a random, but repeatable, kz map.  Success will be a .BSP file created according to the various inputs.

Avoid AI slop?  the jump generators have some generative AI in them.

The map will have 16 CT spawn points along with the usual start/stop timer.

        
Public Beta:
- [X] Timers
  - [ ] CS 2
- [ ] Map Generation
  - [ ] Maze
  - [ ] Column
- [ ] Code Cleanup
  - [ ] Code Inspection?

V2:
- [ ] Difficulty setting
- [ ] CSS
  - [ ] Compiler Step
  - [ ] Timer
  - [ ] Jump Rules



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
    

