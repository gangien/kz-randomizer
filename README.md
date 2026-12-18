KZ Randomizer

Will create a randomized KZ map that should be completable under normal CS settings.  There will be multiple inputs and 1 output, to create a random, but repeatable, kz map.  Success will be a .BSP file created according to the various inputs.

Potentially relying upon SDHLT.  Might be useful to create a structure that can translate into rmf/jmf or map files, for debugging purposes.  

Avoid AI slop?  the jump generators have some generative AI in them.

The map will have 32 CT spawn points along with the usual start/stop timer.


Inputs:
    Settings:
        flags will remain compatible for each major.minor version.
        anything that changes the output, should be it's own version (at least rivision)
        Anything that changes the Input parameters will be it's own minor version

    Asthetics:
        this will be used for textures and such, and should not impact the blocks that appear in game.
        {
            SkyTexture
            WallTexture
            FloorTexture
            JumpTexture
        }
        figure this out exactly

    Seed:
        Some sort of seed, for now, a 64 bit unsigned int that will be the time, by default.
        
TODO:
    Figure out what random procedecure to use
    include seed/settings in map, maybe about room
    use temporary directories for the build, and clean them up
    
