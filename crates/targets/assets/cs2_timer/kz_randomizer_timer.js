import { Entities, Instance } from "cs_script/point_script";

const HIDDEN = "Hidden";

// The run of each player, by their slot. It's running until it has an end.
const runs = new Map();

const layout = () => Entities.FindByName("kz_timer_layout")[0];

function text(seconds) {
    const hundredths = Math.floor(seconds * 100);
    const pad = (n) => String(n).padStart(2, "0");
    return `${pad(Math.floor(hundredths / 6000))}:${pad(Math.floor(hundredths / 100) % 60)}.${pad(hundredths % 100)}`;
}

function show(slot, run) {
    layout()?.SetDialogVariableStringForPlayer(slot, "time", "time", text((run.end ?? Instance.GetGameTime()) - run.start));
}

function start(slot) {
    runs.set(slot, { start: Instance.GetGameTime() });
    layout()?.SetHasClassForPlayer(slot, "timer", "Finished", false);
    layout()?.SetHasClassForPlayer(slot, "timer", HIDDEN, false);
    show(slot, runs.get(slot));
}

function stop(slot) {
    const run = runs.get(slot);
    if (!run || run.end !== undefined) return;
    run.end = Instance.GetGameTime();
    layout()?.SetHasClassForPlayer(slot, "timer", "Finished", true);
    show(slot, run);
}

function clear(slot) {
    runs.delete(slot);
    layout()?.SetHasClassForPlayer(slot, "timer", HIDDEN, true);
}

// A new round can replace the buttons, so this connects any new ones
function connectButtons() {
    for (const [name, press] of [["kz_timer_start", start], ["kz_timer_stop", stop]]) {
        for (const button of Entities.FindByName(name)) {
            if (button.isConnected) continue;
            button.isConnected = true;
            Entities.ConnectOutput({ target: button, output: "OnPressed", callback: ({ activator }) => {
                const slot = activator?.GetPlayerController?.()?.GetPlayerSlot();
                if (slot !== undefined) press(slot);
            } });
        }
    }
}

Instance.OnActivate(connectButtons);
Instance.OnRoundStart(connectButtons);
Instance.OnPlayerReset(({ player }) => {
    const slot = player.GetPlayerController()?.GetPlayerSlot();
    if (slot !== undefined) clear(slot);
});
Instance.OnPlayerDisconnect(({ playerSlot }) => runs.delete(playerSlot));

Instance.SetThink(() => {
    for (const [slot, run] of runs) {
        if (run.end === undefined) show(slot, run);
    }
    Instance.SetNextThink(Instance.GetGameTime() + 0.05);
});
Instance.SetNextThink(Instance.GetGameTime());
