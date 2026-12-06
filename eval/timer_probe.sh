#!/bin/sh
# B05 timer probe: evidence for KI-1 (guest `sleep` never expires).
#
# Busybox ash on this guest has no $((...)) arithmetic, no seq/expr/awk.
# Everything here is literal applets and fixed literals.
# Emits PROBE_* / __PROBE_DONE__ lines for the host driver.

emit_clocksource() {
    if [ -r /sys/devices/system/clocksource/clocksource0/current_clocksource ]; then
        echo "PROBE_CLOCKSOURCE `cat /sys/devices/system/clocksource/clocksource0/current_clocksource`"
    else
        echo "PROBE_CLOCKSOURCE absent"
    fi
}

emit_uptime() {
    echo "PROBE_UPTIME_$1 `cat /proc/uptime`"
}

emit_timerlist() {
    echo "PROBE_TIMERLIST_$1_BEGIN"
    head -n 40 /proc/timer_list
    echo "PROBE_TIMERLIST_$1_END"
}

emit_interrupts() {
    echo "PROBE_INTERRUPTS_$1_BEGIN"
    cat /proc/interrupts
    echo "PROBE_INTERRUPTS_$1_END"
}

emit_clocksource
emit_uptime A
emit_timerlist A
emit_interrupts A

# Bounded busy delay. NOTE: the guest `sleep` itself is the bug (KI-1), so
# a deterministic pipe workload is used instead.
yes | head -n 200000 > /dev/null
echo "PROBE_BUSY_DONE"

emit_uptime B
emit_interrupts B
emit_timerlist B

echo "__PROBE_DONE__"
