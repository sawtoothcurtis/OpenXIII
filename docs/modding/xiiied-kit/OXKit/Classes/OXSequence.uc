//=============================================================================
// OXSequence: plays a list of steps, from top to bottom, when its Tag is
// triggered (or at the start of the level). Fill Steps in the editor: Add a
// line, pick its Kind in the drop-down list, then fill the fields of that Kind
// (the other fields are ignored).
//=============================================================================
class OXSequence extends Actor
    placeable;

// The kinds of steps.
enum EOXStepKind
{
    Step_Wait,          // Seconds
    Step_TriggerEvent,  // EventName
    Step_Message,       // Text, Duration
    Step_PlaySound,     // GameSound, FromActorTag, WaveFile, bWaveLoop, WaveVolume
    Step_MoveTo,        // CharacterTag, DestinationTag, Speed, StopDistance, bWaitUntilArrived, WalkAnim, StopAnim, TimeLimit
    Step_PlayAnim,      // CharacterTag, AnimName, Rate, BlendTime, bLoop, bWaitUntilEnd
    Step_WaitForEvent,  // EventName
    Step_Objective      // GoalNumber
};

// One step. Only the fields of its Kind are read. A field left at 0 takes the
// value given in brackets.
struct OXStepLine
{
    var() EOXStepKind Kind;        // What this step does.
    var() float Seconds;           // Wait: how long, in seconds.
    var() name EventName;          // TriggerEvent: the event to fire. WaitForEvent: the event to wait for.
    var() string Text;             // Message: the text to show.
    var() float Duration;          // Message: seconds on screen (5).
    var() Sound GameSound;         // PlaySound: a sound picked in the Sound browser.
    var() name FromActorTag;       // PlaySound: Tag of the actor the sound comes from. Empty: the sequence.
    var() string WaveFile;         // PlaySound, OpenXIII only: file in the mod's sounds folder.
    var() bool bWaveLoop;          // PlaySound, OpenXIII only: the WAV plays again and again.
    var() float WaveVolume;        // PlaySound, OpenXIII only: volume of the WAV, 0 to 1 (1).
    var() name CharacterTag;       // MoveTo, PlayAnim: Tag of the character.
    var() name DestinationTag;     // MoveTo: Tag of the actor to walk to.
    var() float Speed;             // MoveTo: walking speed (the character's own speed).
    var() float StopDistance;      // MoveTo: stops when this close to the destination (40).
    var() bool bWaitUntilArrived;  // MoveTo: the sequence waits until the character is there.
    var() name WalkAnim;           // MoveTo: animation while walking (the Cine2 WalkAnim).
    var() name StopAnim;           // MoveTo: animation when arrived (the Cine2 WaitAnim).
    var() float TimeLimit;         // MoveTo: gives up after this many seconds (30).
    var() name AnimName;           // PlayAnim: name of the animation.
    var() float Rate;              // PlayAnim: speed of the animation (1).
    var() float BlendTime;         // PlayAnim: blend time from the previous animation, in seconds.
    var() bool bLoop;              // PlayAnim: plays again and again.
    var() bool bWaitUntilEnd;      // PlayAnim: the sequence waits until the animation is over (not with bLoop).
    var() int GoalNumber;          // Objective: number of the objective in MapInfo (0 = the first one).
    var() string Note;             // Free text for you. The game ignores it.
};

var() array<OXStepLine> Steps;    // The steps, played in order.
var() int PlayCount;              // How many times the steps are played when started. 0 = again and again.
var() bool bStartAtLevelStart;    // Starts by itself when the level starts (otherwise: when its Tag is triggered).
var() bool bOnlyOnce;             // Once it has played, later triggers are ignored.

var int StepIndex, Round;
var float StepWait, RoundStart;
var bool bPlayed;

// What the running step waits for.
var Pawn StepPawn;
var OXEventWaiter StepWaiter;

// Characters walking because of a MoveTo step.
struct OXMove
{
    var Pawn P;
    var Actor Dest;
    var float StopDistance;
    var float EndTime;
    var float OldSpeed;
    var name StopAnim;
};
var array<OXMove> Moves;

function KitLog(string S)
{
    Log("OXKit t=" $ Level.TimeSeconds @ Name $ ":" @ S);
}

event PostBeginPlay()
{
    Super.PostBeginPlay();
    // A little later: the level's own initial state is set after PostBeginPlay, and the
    // level's sounds are loaded by then.
    if (bStartAtLevelStart)
        SetTimer(0.1, false);
}

event Timer()
{
    if (!IsInState('Running') && !(bOnlyOnce && bPlayed))
        GotoState('Running');
}

event Trigger(Actor Other, Pawn EventInstigator)
{
    if (bOnlyOnce && bPlayed)
        return;
    KitLog("triggered," @ Steps.Length @ "steps");
    Instigator = EventInstigator;
    GotoState('Running');
}

// The first actor of this class with this Tag.
function Actor FindActor(name WantedTag, optional class<Actor> WantedClass)
{
    local Actor A;

    if (WantedTag == '' || WantedTag == 'None')
        return None;
    if (WantedClass == None)
        WantedClass = class'Actor';
    foreach AllActors(WantedClass, A, WantedTag)
        return A;
    return None;
}

// The player's character (the first player).
function Pawn PlayerPawn()
{
    local Controller C;

    for (C = Level.ControllerList; C != None; C = C.NextController)
        if (PlayerController(C) != None && C.Pawn != None)
            return C.Pawn;
    return None;
}

// Adds a step of this kind (0 = Wait ... 7 = Objective, the order of EOXStepKind) at the
// end of the list and returns its number, for scripts that build sequences.
function int AddStep(byte Kind)
{
    local int i;

    i = Steps.Length;
    Steps.Length = i + 1;
    switch (Kind)
    {
        case 0: Steps[i].Kind = Step_Wait; break;
        case 1: Steps[i].Kind = Step_TriggerEvent; break;
        case 2: Steps[i].Kind = Step_Message; break;
        case 3: Steps[i].Kind = Step_PlaySound; break;
        case 4: Steps[i].Kind = Step_MoveTo; break;
        case 5: Steps[i].Kind = Step_PlayAnim; break;
        case 6: Steps[i].Kind = Step_WaitForEvent; break;
        case 7: Steps[i].Kind = Step_Objective; break;
    }
    return i;
}

// Short text for the log (XIII.log in the original, the console of OpenXIII).
function string Describe(int i)
{
    switch (Steps[i].Kind)
    {
        case Step_Wait:          return "wait" @ Steps[i].Seconds;
        case Step_TriggerEvent:  return "event" @ Steps[i].EventName;
        case Step_Message:       return "message" @ Steps[i].Text;
        case Step_PlaySound:     return "sound" @ Steps[i].GameSound @ Steps[i].WaveFile;
        case Step_MoveTo:        return "move" @ Steps[i].CharacterTag @ "to" @ Steps[i].DestinationTag;
        case Step_PlayAnim:      return "anim" @ Steps[i].CharacterTag @ Steps[i].AnimName;
        case Step_WaitForEvent:  return "wait for event" @ Steps[i].EventName;
        case Step_Objective:     return "objective" @ Steps[i].GoalNumber;
    }
    return "unknown";
}

// Starts step i. Result: 0 = done, go on at once; >0 = wait this many seconds;
// <0 = wait until IsStepDone(i) (checked every 0.05 s).
function float StartStep(int i)
{
    switch (Steps[i].Kind)
    {
        case Step_Wait:          return FMax(Steps[i].Seconds, 0);
        case Step_TriggerEvent:  return DoTriggerEvent(i);
        case Step_Message:       return DoMessage(i);
        case Step_PlaySound:     return DoPlaySound(i);
        case Step_MoveTo:        return DoMoveTo(i);
        case Step_PlayAnim:      return DoPlayAnim(i);
        case Step_WaitForEvent:  return DoWaitForEvent(i);
        case Step_Objective:     return DoObjective(i);
    }
    return 0;
}

function bool IsStepDone(int i)
{
    switch (Steps[i].Kind)
    {
        case Step_MoveTo:
            return !IsMoving(StepPawn);
        case Step_PlayAnim:
            return StepPawn == None || StepPawn.bDeleteMe || !StepPawn.IsAnimating(0);
        case Step_WaitForEvent:
            if (StepWaiter == None || StepWaiter.bDeleteMe)
                return true;
            if (!StepWaiter.bReceived)
                return false;
            StepWaiter.Destroy();
            StepWaiter = None;
            return true;
    }
    return true;
}

// Fire an event, like the Event of a trigger.
function float DoTriggerEvent(int i)
{
    if (Steps[i].EventName != '' && Steps[i].EventName != 'None')
        TriggerEvent(Steps[i].EventName, self, Instigator);
    return 0;
}

// Show a text on the screen, the way the game's MessageTrigger does.
function float DoMessage(int i)
{
    local MessageTrigger M;

    // The game's own MessageTrigger shows the text to the player, then removes itself.
    M = Spawn(class'MessageTrigger', self);
    if (M != None)
    {
        M.SetCollision(false, false, false);
        M.TriggeredMsg = Steps[i].Text;
        if (Steps[i].Duration > 0)
            M.fMessageDuration = Steps[i].Duration;
        else
            M.fMessageDuration = 5;
        M.Trigger(self, Instigator);
        if (M != None && !M.bDeleteMe)
        {
            KitLog("message: no player to show it to");
            M.Destroy();
        }
    }
    return 0;
}

// Play a sound from an actor (3D: heard from where the actor is).
function float DoPlaySound(int i)
{
    local Actor From;
    local Sound Snd;
    local float Vol;

    From = FindActor(Steps[i].FromActorTag);
    if (From == None)
        From = self;
    Vol = Steps[i].WaveVolume;
    if (Vol <= 0)
        Vol = 1;
    Snd = class'OXSound'.static.FindWave(Steps[i].WaveFile, Steps[i].bWaveLoop, Vol);
    if (Snd == None)
        Snd = Steps[i].GameSound;
    if (Snd != None)
        From.PlaySound(Snd);
    KitLog("sound" @ Snd @ "from" @ From.Name);
    return 0;
}

// A character walks in a straight line to a destination actor.
function float DoMoveTo(int i)
{
    local Actor Dest;
    local float StopDistance, TimeLimit;

    StepPawn = Pawn(FindActor(Steps[i].CharacterTag, class'Pawn'));
    Dest = FindActor(Steps[i].DestinationTag);
    if (StepPawn == None || Dest == None)
    {
        KitLog("move: no character" @ Steps[i].CharacterTag @ "or no destination" @ Steps[i].DestinationTag);
        return 0;
    }
    StopDistance = Steps[i].StopDistance;
    if (StopDistance <= 0)
        StopDistance = 40;
    TimeLimit = Steps[i].TimeLimit;
    if (TimeLimit <= 0)
        TimeLimit = 30;
    StartMove(StepPawn, Dest, StopDistance, Steps[i].Speed, Steps[i].WalkAnim, Steps[i].StopAnim, TimeLimit);
    if (Steps[i].bWaitUntilArrived)
        return -1;
    return 0;
}

// A character plays one of its animations.
function float DoPlayAnim(int i)
{
    local name Seq;
    local float Frame, AnimRate, Rate;

    StepPawn = Pawn(FindActor(Steps[i].CharacterTag, class'Pawn'));
    if (StepPawn == None)
    {
        KitLog("anim: no character" @ Steps[i].CharacterTag);
        return 0;
    }
    Rate = Steps[i].Rate;
    if (Rate <= 0)
        Rate = 1;
    if (Steps[i].bLoop)
        StepPawn.LoopAnim(Steps[i].AnimName, Rate, Steps[i].BlendTime);
    else
        StepPawn.PlayAnim(Steps[i].AnimName, Rate, Steps[i].BlendTime);
    StepPawn.GetAnimParams(0, Seq, Frame, AnimRate);
    KitLog("anim" @ StepPawn.Name @ "now plays" @ Seq);
    if (Steps[i].bWaitUntilEnd && !Steps[i].bLoop)
        return -1;
    return 0;
}

// Pause the sequence until an event happens.
function float DoWaitForEvent(int i)
{
    StepWaiter = Spawn(class'OXEventWaiter', self);
    StepWaiter.Tag = Steps[i].EventName;
    return -1;
}

// Complete one of the level's objectives, the way the game's XIIIGoalTrigger does.
function float DoObjective(int i)
{
    local XIIIGoalTrigger G;

    // The game's own goal trigger does the work, then removes itself.
    G = Spawn(class'XIIIGoalTrigger', self);
    if (G != None)
    {
        G.SetCollision(false, false, false);
        G.GoalNumber = Steps[i].GoalNumber;
        G.Trigger(self, PlayerPawn());
    }
    return 0;
}

function StartMove(Pawn P, Actor Dest, float StopDistance, float Speed, name WalkAnim, name StopAnim, float TimeLimit)
{
    local int i;

    StopMove(P);
    i = Moves.Length;
    Moves.Length = i + 1;
    Moves[i].P = P;
    Moves[i].Dest = Dest;
    Moves[i].StopDistance = FMax(StopDistance, 1);
    Moves[i].EndTime = Level.TimeSeconds + TimeLimit;
    Moves[i].OldSpeed = P.GroundSpeed;
    if (Speed > 0)
        P.GroundSpeed = Speed;
    if (WalkAnim == '' && Cine2(P) != None)
        WalkAnim = Cine2(P).WalkAnim;
    if (StopAnim == '' && Cine2(P) != None)
        StopAnim = Cine2(P).WaitAnim;
    Moves[i].StopAnim = StopAnim;
    if (P.Physics == PHYS_None)
        P.SetPhysics(PHYS_Walking);
    if (WalkAnim != '')
        P.LoopAnim(WalkAnim, 1.0, 0.2);
    KitLog("move" @ P.Name @ "from" @ P.Location @ "to" @ Dest.Name @ Dest.Location);
}

function bool IsMoving(Pawn P)
{
    local int i;

    for (i = 0; i < Moves.Length; i++)
        if (Moves[i].P == P)
            return true;
    return false;
}

function StopMove(Pawn P)
{
    local int i;

    for (i = 0; i < Moves.Length; i++)
        if (Moves[i].P == P)
        {
            EndMove(i);
            return;
        }
}

function EndMove(int i)
{
    local Pawn P;

    P = Moves[i].P;
    if (P != None && !P.bDeleteMe)
    {
        P.Acceleration = vect(0,0,0);
        P.Velocity.X = 0;
        P.Velocity.Y = 0;
        P.GroundSpeed = Moves[i].OldSpeed;
        if (Moves[i].StopAnim != '')
            P.LoopAnim(Moves[i].StopAnim, 1.0, 0.2);
        KitLog("move" @ P.Name @ "ends at" @ P.Location);
    }
    Moves.Remove(i, 1);
}

event Tick(float DeltaTime)
{
    local int i;
    local vector D;
    local Pawn P;

    for (i = Moves.Length - 1; i >= 0; i--)
    {
        P = Moves[i].P;
        if (P == None || P.bDeleteMe || Moves[i].Dest == None)
        {
            Moves.Remove(i, 1);
            continue;
        }
        D = Moves[i].Dest.Location - P.Location;
        D.Z = 0;
        if (VSize(D) <= Moves[i].StopDistance || Level.TimeSeconds > Moves[i].EndTime)
        {
            EndMove(i);
            continue;
        }
        if (P.Physics == PHYS_None)
            P.SetPhysics(PHYS_Walking);
        P.Acceleration = Normal(D) * P.AccelRate;
        P.SetRotation(rotator(D));
    }
}

state Running
{
    ignores Trigger;

Begin:
    Round = 0;
Again:
    RoundStart = Level.TimeSeconds;
    StepIndex = 0;
    while (StepIndex < Steps.Length)
    {
        KitLog("step" @ StepIndex @ Describe(StepIndex));
        StepWait = StartStep(StepIndex);
        if (StepWait > 0)
            Sleep(StepWait);
        else if (StepWait < 0)
        {
            while (!IsStepDone(StepIndex))
                Sleep(0.05);
        }
        StepIndex++;
    }
    Round++;
    if (PlayCount <= 0 || Round < PlayCount)
    {
        // Steps that all take no time: wait a little between two rounds.
        if (Level.TimeSeconds == RoundStart)
            Sleep(0.1);
        Goto('Again');
    }
    bPlayed = true;
    KitLog("done");
    GotoState('');
}

defaultproperties
{
    PlayCount=1
    bHidden=true
    Texture=Texture'Engine.S_Keypoint'
}
