KZ Randomizer

Will create a randomized KZ map that should be completable under normal CS settings.  There will be multiple inputs and 1 output, to create a random, but repeatable, kz map.  Success will be a .BSP file created according to the various inputs.

Potentially relying upon SDHLT.  Might be useful to create a structure that can translate into rmf/jmf or map files, for debugging purposes.  

Please no AI slop.

The map will have 32 CT spawn points along with the usual start/stop timer.


Inputs:
    Settings:
        {
            Version (32 bit unsigned int: major, minor, revision, build)
            Magic ("KZGARAND")
            Type (8 bit enum: 'run', 'block', 'bhop', 'mixed' ...?)
                run: 1 continous canal of jumps.  
                block: a typical block map.
                bhop: similiar to run, only with bhops
                mixed: will have various different approaches throughout the map.  What I expect people to use the most, but maybe the hardest to develop
            Difficulty (8 bit enum: 'easy', 'medium', 'hard', 'extreme')
            Length (8 bit unsigned int, that is dependant on Type)
            Flags: (32 bit unsigned int)
                0: lj room?
                1: timer?
                
        }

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
    
