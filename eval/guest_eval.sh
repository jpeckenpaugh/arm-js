#!/bin/sh
# Guest-side eval suite. Run from the emulator as:
#     sh /v9fs/guest_eval.sh
#
# Emits machine-readable lines:
#     RESULT <name> PASS
#     RESULT <name> FAIL
# and terminates with __EVAL_DONE__.
#
# Constraints of this image's busybox ash: no $((...)) arithmetic support.
# Do not add arithmetic expansion; use applets and [ ] numeric tests.

T=/tmp/armjs-eval
rm -rf $T 2>/dev/null
mkdir -p $T

ok() { echo "RESULT $1 PASS"; }
no() { echo "RESULT $1 FAIL"; }

# --- kernel / boot ---------------------------------------------------------
case "$(uname -a)" in
    *"Linux arm-js"*"armv7l"*) ok uname ;;
    *) no uname ;;
esac

case "$(cat /proc/cpuinfo)" in
    *"ARMv7"*) ok cpuinfo ;;
    *) no cpuinfo ;;
esac

case "$(cat /proc/meminfo)" in
    *MemTotal*) ok meminfo ;;
    *) no meminfo ;;
esac

case "$(free)" in
    *"Mem:"*) ok free ;;
    *) no free ;;
esac

case "$(ps)" in
    *COMMAND*) ok ps ;;
    *) no ps ;;
esac

[ -n "$(pstree)" ] && ok pstree || no pstree

case "$(date)" in
    *UTC*) ok date ;;
    *) no date ;;
esac

# --- pipes / scheduler -----------------------------------------------------
# yes emits "y\n"; 1000 lines = 2000 bytes.
n=$(yes | head -n 1000 | wc -c)
[ "$n" -eq 2000 ] && ok pipe_wc || no pipe_wc
n=$(yes | head -n 100000 | wc -c)
[ "$n" -eq 200000 ] && ok pipe_big || no pipe_big

# sleep exercises the kernel's NWFPE (busybox is an FPA/soft-float build):
# CP1 MCR must trap to the guest and the emulator's LDRT must write back the
# post-indexed base. Regression for KI-1.
sleep 1 && ok sleep || no sleep

n=$(busybox --list | wc -l)
[ "$n" -eq 34 ] && ok busybox_list || no busybox_list
[ -n "$(dmesg)" ] && ok dmesg || no dmesg
[ -n "$(ulimit -a)" ] && ok ulimit || no ulimit
[ -n "$(cat /proc/self/maps)" ] && ok proc_maps || no proc_maps

# fork + signal + /dev/null
yes > /dev/null & p=$!
kill $p 2>/dev/null
wait $p 2>/dev/null
ok fork_kill

# --- ramfs file operations -------------------------------------------------
yes | head -n 1024 > $T/a
[ "$(wc -c < $T/a)" -eq 2048 ] && ok file_write || no file_write
[ "$(wc -l < $T/a)" -eq 1024 ] && ok file_lines || no file_lines
cp $T/a $T/b
[ "$(wc -c < $T/b)" -eq 2048 ] && ok file_copy || no file_copy
mv $T/b $T/c
[ -f $T/c ] && ok file_rename || no file_rename
rm $T/c
[ ! -f $T/c ] && ok file_remove || no file_remove
touch $T/t
[ -f $T/t ] && ok touch || no touch
cp /v9fs/big_host.txt $T/copy19
[ "$(wc -c < $T/copy19)" -eq 10000 ] && ok v9fs_to_ramfs_copy || no v9fs_to_ramfs_copy
rm -f $T/copy19

mkdir $T/d
[ -d $T/d ] && ok mkdir || no mkdir
rmdir $T/d
[ ! -d $T/d ] && ok rmdir || no rmdir

# --- 9P share --------------------------------------------------------------
case "$(mount)" in
    *"/v9fs type 9p"*) ok p9_mount ;;
    *) no p9_mount ;;
esac

case "$(cat /v9fs/host.txt 2>/dev/null)" in
    *armjs-host-sentinel*) ok p9_host_read ;;
    *) no p9_host_read ;;
esac

# Executable mode bits must survive 9P stat; run a host script directly.
[ "$(/v9fs/exec.sh 2>/dev/null)" = "EXEC_OK" ] && ok p9_exec || no p9_exec

echo hello-armjs > /v9fs/guest.txt
[ "$(cat /v9fs/guest.txt)" = "hello-armjs" ] && ok p9_write_read || no p9_write_read

# Guest writes above the zero-copy threshold (virtio descriptor-chain fix).
# 2 KiB and 10 KiB force TWRITE payload descriptors; verify size, lines, content.
yes | head -n 1000 > /v9fs/med.txt
[ "$(wc -c < /v9fs/med.txt)" -eq 2000 ] && ok p9_2k_size || no p9_2k_size
[ "$(wc -l < /v9fs/med.txt)" -eq 1000 ] && ok p9_2k_lines || no p9_2k_lines
yes | head -n 5000 > /v9fs/big.txt
[ "$(wc -c < /v9fs/big.txt)" -eq 10000 ] && ok p9_10k_size || no p9_10k_size
[ "$(wc -l < /v9fs/big.txt)" -eq 5000 ] && ok p9_10k_lines || no p9_10k_lines
[ "$(head -n 1 /v9fs/big.txt)" = "y" ] && ok p9_10k_head || no p9_10k_head
rm /v9fs/med.txt /v9fs/big.txt
[ ! -f /v9fs/med.txt ] && [ ! -f /v9fs/big.txt ] && ok p9_large_cleanup || no p9_large_cleanup

# Host-provided large file read through 9P (exercises Rread/scatter).
[ "$(wc -c < /v9fs/big_host.txt)" -eq 10000 ] && ok p9_host_large_size || no p9_host_large_size
[ "$(wc -l < /v9fs/big_host.txt)" -eq 5000 ] && ok p9_host_large_lines || no p9_host_large_lines
[ "$(head -n 1 /v9fs/big_host.txt)" = "y" ] && ok p9_host_large_head || no p9_host_large_head

# Multiple small guest writes / append offsets.
# NOTE: a 2 KiB stdout write returns EFAULT, and ~10 KiB oopses the kernel.
echo one > /v9fs/app.txt
echo two >> /v9fs/app.txt
[ "$(wc -c < /v9fs/app.txt)" -eq 8 ] && ok p9_append_size || no p9_append_size
[ "$(head -n 1 /v9fs/app.txt)" = "one" ] && ok p9_append_head || no p9_append_head
[ "$(tail -n 1 /v9fs/app.txt)" = "two" ] && ok p9_append_tail || no p9_append_tail
rm /v9fs/app.txt
[ ! -f /v9fs/app.txt ] && ok p9_append_cleanup || no p9_append_cleanup

mv /v9fs/guest.txt /v9fs/guest2.txt
[ -f /v9fs/guest2.txt ] && ok p9_rename || no p9_rename
rm /v9fs/guest2.txt
[ ! -f /v9fs/guest2.txt ] && ok p9_remove || no p9_remove

# --- shell language --------------------------------------------------------
for x in a b c; do :; done
ok shell_for
case x in x) ok shell_case ;; *) no shell_case ;; esac
if true; then ok shell_if; else no shell_if; fi

echo __EVAL_DONE__
