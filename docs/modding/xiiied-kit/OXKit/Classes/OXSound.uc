//=============================================================================
// OXSound: a sound placed in the level, switched on and off by its Tag.
// GameSound plays in both XIII and OpenXIII. WaveFile is for OpenXIII only:
// a WAV or OGG file in the mod's "sounds" folder, played instead of GameSound.
// How far it is heard: the RollOff fields every actor has (SaturationDistance:
// full volume up to there; StabilisationDistance: quiet from there on).
//=============================================================================
class OXSound extends Actor
    placeable;

var(OXSound) Sound GameSound;     // A sound of the game (pick it in the Sound browser).
var(OXSound) string WaveFile;     // OpenXIII only: file name in the mod's sounds folder ("waves.wav").
var(OXSound) bool bLoop;          // OpenXIII only: the WAV plays again and again.
var(OXSound) float Volume;        // OpenXIII only: volume of the WAV, 0 to 1.
var(OXSound) bool bInitiallyOn;   // Playing when the level starts.

var bool bOn;
var Sound Playing;

// The sound of a mod's WAV or OGG file in OpenXIII ("Mod.<file name>", looped or
// quieter when asked). None in the original XIII, which has no such sounds.
static function Sound FindWave(string File, bool bLooped, float Vol)
{
    local int i;
    local string Path;

    if (File == "")
        return None;
    // "sounds/waves.wav" -> "waves"
    i = InStr(File, "/");
    while (i >= 0)
    {
        File = Mid(File, i + 1);
        i = InStr(File, "/");
    }
    i = InStr(File, "\\");
    while (i >= 0)
    {
        File = Mid(File, i + 1);
        i = InStr(File, "\\");
    }
    i = InStr(File, ".");
    if (i >= 0)
        File = Left(File, i);
    Path = "Mod." $ File;
    if (bLooped)
        Path = Path $ "#loop";
    i = int(FClamp(Vol, 0, 1) * 100 + 0.5);
    if (i < 100)
        Path = Path $ "#vol" $ i;
    return Sound(DynamicLoadObject(Path, class'Sound', true));
}

event PostBeginPlay()
{
    Super.PostBeginPlay();
    // A little later: the level's sounds are loaded by then.
    if (bInitiallyOn)
        SetTimer(0.1, false);
}

event Timer()
{
    if (!bOn)
        TurnOn();
}

event Trigger(Actor Other, Pawn EventInstigator)
{
    if (bOn)
        TurnOff();
    else
        TurnOn();
}

function TurnOn()
{
    Playing = FindWave(WaveFile, bLoop, Volume);
    if (Playing == None)
        Playing = GameSound;
    if (Playing != None)
        PlaySound(Playing);
    bOn = true;
    Log("OXKit t=" $ Level.TimeSeconds @ Name $ ": on, plays" @ Playing);
}

function TurnOff()
{
    if (Playing != None)
        StopSound(Playing);
    bOn = false;
    Log("OXKit t=" $ Level.TimeSeconds @ Name $ ": off");
}

defaultproperties
{
    bHidden=true
    bLoop=true
    Volume=1
    bInitiallyOn=true
    Texture=Texture'Engine.S_Ambient'
}
