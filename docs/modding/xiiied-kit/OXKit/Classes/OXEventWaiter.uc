// Used by the WaitForEvent step: notes that its Tag was triggered.
class OXEventWaiter extends Actor
    notplaceable;

var bool bReceived;

event Trigger(Actor Other, Pawn EventInstigator)
{
    bReceived = true;
}

defaultproperties
{
    bHidden=true
}
