#!/usr/bin/env bash
# Black-box comparison with the socat installed on the system. Runs socat
# and socat-rs on the same loopback scenarios and compares the bytes that
# come out, the exit status and the -x / -v dumps (with the time stamps
# masked). Scenarios with a server run every pairing: socat and socat-rs as
# server, each with socat and socat-rs as client. Listeners bind to
# 127.0.0.1, ::1 or temporary unix sockets only.
set -u

RS="${RS_BIN:-./target/release/socat-rs}"
ORIG="${ORIG_BIN:-$(command -v socat || true)}"

if [ -z "$ORIG" ] || [ ! -x "$ORIG" ]; then
    echo "socat not found, skipping comparison"
    exit 0
fi
if [ ! -x "$RS" ]; then
    echo "build the release binary first: cargo build --release"
    exit 1
fi
RS="$(cd "$(dirname "$RS")" && pwd)/$(basename "$RS")"

dir="$(mktemp -d "${TMPDIR:-/tmp}/socat-rs-compare.XXXXXX")"
servers=()
cleanup() {
    for p in "${servers[@]}"; do
        kill "$p" 2> /dev/null
    done
    wait 2> /dev/null
    rm -rf "$dir"
}
trap cleanup EXIT

pass=0
diffs=0

free_port() {
    python3 -c 'import socket,sys; s=socket.socket(socket.AF_INET, getattr(socket, sys.argv[1])); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])' "${1:-SOCK_STREAM}"
}

# Masks the dump time stamps and the program name and PID of messages.
mask() {
    sed -E -e 's#[0-9]{4}/[0-9]{2}/[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2}\.[0-9]{9}#TIME#' \
        -e 's#^[0-9]{4}/[0-9]{2}/[0-9]{2} [0-9:]{8} socat(-rs)?\[[0-9]+\] #LOG #'
}

# run TOOL INPUTFILE ARGS... -> $dir/out, $dir/err, $dir/code
run() {
    local tool="$1" input="$2"
    shift 2
    timeout 20 "$tool" "$@" < "$input" > "$dir/out" 2> "$dir/err.raw"
    echo $? > "$dir/code"
    mask < "$dir/err.raw" > "$dir/err"
}

report() {
    local label="$1" same="$2" detail="$3"
    if [ "$same" = yes ]; then
        echo "ok    $label"
        pass=$((pass + 1))
    else
        echo "DIFF  $label"
        printf '%s\n' "$detail" | head -12
        diffs=$((diffs + 1))
    fi
}

# local_case LABEL INPUT ERR(yes|no) ARGS...: both tools, same arguments;
# compares stdout, the exit status and, with ERR=yes, stderr.
local_case() {
    local label="$1" input="$2" with_err="$3"
    shift 3
    run "$ORIG" "$input" "$@"
    mv "$dir/out" "$dir/a.out"; mv "$dir/err" "$dir/a.err"; mv "$dir/code" "$dir/a.code"
    run "$RS" "$input" "$@"
    local same=yes detail=""
    cmp -s "$dir/a.out" "$dir/out" || { same=no; detail+="stdout differs"$'\n'; }
    cmp -s "$dir/a.code" "$dir/code" || { same=no; detail+="exit status socat $(cat "$dir/a.code"), socat-rs $(cat "$dir/code")"$'\n'; }
    if [ "$with_err" = yes ] && ! cmp -s "$dir/a.err" "$dir/err"; then
        same=no
        detail+="$(diff "$dir/a.err" "$dir/err")"
    fi
    report "$label" "$same" "$detail"
}

# Waits until something listens: tcp PORT, udp PORT, unix PATH or
# abstract NAME.
wait_listen() {
    local kind="$1" what="$2"
    for _ in $(seq 100); do
        case "$kind" in
            tcp) ss -Hltn "sport = :$what" 2> /dev/null | grep -q . && return ;;
            udp) ss -Hlun "sport = :$what" 2> /dev/null | grep -q . && return ;;
            unix) [ -S "$what" ] && return ;;
            abstract) ss -Hlx 2> /dev/null | grep -q "@$what" && return ;;
        esac
        sleep 0.05
    done
}

# pair_case LABEL INPUT KIND WHAT SERVER-ADDRS CLIENT-ARGS [noerr]: for
# each server tool and client tool, starts a fresh one-shot server, runs
# the client and compares stdout, exit status and, unless noerr is given,
# stderr (the client's -x dumps) across all four runs.
pair_case() {
    local label="$1" input="$2" kind="$3" what="$4" srv="$5" cli="$6" noerr="${7:-}"
    local first="" same=yes detail="" n=0
    for s in "$ORIG" "$RS"; do
        for c in "$ORIG" "$RS"; do
            [ "$kind" = unix ] && rm -f "$what"
            local sargs cargs
            eval "sargs=($srv)"
            eval "cargs=($cli)"
            "$s" -T 5 "${sargs[@]}" > /dev/null 2>&1 &
            local spid=$!
            servers+=("$spid")
            wait_listen "$kind" "$what"
            run "$c" "$input" "${cargs[@]}"
            kill "$spid" 2> /dev/null
            wait "$spid" 2> /dev/null
            local sig
            sig="$(cat "$dir/code")|$(od -An -tx1 "$dir/out" | tr -d ' \n')"
            [ -z "$noerr" ] && sig="$sig|$(cat "$dir/err")"
            n=$((n + 1))
            if [ -z "$first" ]; then
                first="$sig"
            elif [ "$sig" != "$first" ]; then
                same=no
                detail+="server $(basename "$s") client $(basename "$c") differs from socat/socat"$'\n'
                detail+="$(diff <(printf '%s\n' "$first") <(printf '%s\n' "$sig"))"$'\n'
            fi
        done
    done
    report "$label ($n runs)" "$same" "$detail"
}

printf 'hello socat\n' > "$dir/hello"
printf 'line one\r\nline\ttwo\001\002\177\n' > "$dir/mixed"
python3 -c 'import sys; sys.stdout.buffer.write(bytes(range(256)) + b"text line\n" * 3)' > "$dir/binary"
python3 -c 'import sys; sys.stdout.buffer.write(bytes(i * 7 % 251 for i in range(300000)))' > "$dir/big"
: > "$dir/empty"

echo "Local addresses"
local_case "stdio through an unnamed pipe" "$dir/hello" yes - PIPE
local_case "-x dump through a pipe" "$dir/hello" yes -x - PIPE
local_case "-x -v dump of binary data" "$dir/binary" yes -x -v -u - STDOUT
local_case "-v dump with CR, tab and control bytes" "$dir/mixed" yes -v -u - STDOUT
local_case "-v dump of binary data" "$dir/binary" yes -v -u - STDOUT
local_case "-x -v -b 7 in small blocks" "$dir/hello" yes -x -v -b 7 -u - STDOUT
local_case "EXEC with pipes" "$dir/hello" yes - "EXEC:tr a-z A-Z,pipes"
local_case "EXEC with a socketpair" "$dir/hello" yes - "EXEC:tr a-z A-Z"
local_case "SYSTEM sees EOF (half-close)" "$dir/big" yes - "SYSTEM:wc -c"
local_case "EXEC with a pty, raw, echo=0" "$dir/hello" no - "EXEC:cat,pty,raw,echo=0"
local_case "SYSTEM with stderr" "$dir/empty" yes - "SYSTEM:echo to-stderr >&2,stderr"
local_case "named pipe echo" "$dir/hello" yes - "PIPE:$dir/fifo"

for t in socat socat-rs; do
    bin="$ORIG"
    [ "$t" = socat-rs ] && bin="$RS"
    "$bin" -u OPEN:"$dir/big" CREATE:"$dir/copy-$t" 2> /dev/null
    "$bin" -U CREATE:"$dir/back-$t" OPEN:"$dir/big" 2> /dev/null
    for line in one two; do
        echo "$line" | "$bin" -u - OPEN:"$dir/append-$t",creat,append 2> /dev/null
    done
    echo three | "$bin" -u - "$dir/append-$t" 2> /dev/null
done
same=yes
cmp -s "$dir/copy-socat" "$dir/copy-socat-rs" && cmp -s "$dir/copy-socat" "$dir/big" || same=no
report "-u file copy, OPEN to CREATE" "$same" "copies differ"
same=yes
cmp -s "$dir/back-socat" "$dir/back-socat-rs" && cmp -s "$dir/back-socat" "$dir/big" || same=no
report "-U file copy, OPEN to CREATE" "$same" "copies differ"
same=yes
cmp -s "$dir/append-socat" "$dir/append-socat-rs" || same=no
report "OPEN creat,append and GOPEN append" "$same" "$(diff "$dir/append-socat" "$dir/append-socat-rs")"

echo
echo "Exit status and messages on errors"
local_case "no addresses" "$dir/empty" yes
local_case "unknown option" "$dir/empty" yes -Z - -
local_case "unknown address type" "$dir/empty" yes - FOO:bar
local_case "wrong number of parameters" "$dir/empty" yes - TCP:127.0.0.1
local_case "unknown address option" "$dir/empty" yes - TCP:127.0.0.1:1,foo=3
local_case "option not for this type" "$dir/empty" yes - OPEN:/etc/hostname,fork
local_case "missing file" "$dir/empty" no - OPEN:"$dir/nonexistent"
p="$(free_port)"
local_case "connection refused" "$dir/empty" no - TCP:127.0.0.1:"$p"
local_case "-t needs a value" "$dir/empty" yes -t

echo
echo "Clients and servers"
p="$(free_port)"
pair_case "TCP echo" "$dir/hello" tcp "$p" "TCP-LISTEN:$p,bind=127.0.0.1,reuseaddr PIPE" "- TCP:127.0.0.1:$p"
p="$(free_port)"
pair_case "TCP echo with -x dump" "$dir/hello" tcp "$p" "TCP-LISTEN:$p,bind=127.0.0.1,reuseaddr PIPE" "-x - TCP:127.0.0.1:$p"
p="$(free_port)"
pair_case "TCP half-close to wc -c" "$dir/big" tcp "$p" "TCP-LISTEN:$p,bind=127.0.0.1,reuseaddr 'SYSTEM:wc -c'" "- TCP:127.0.0.1:$p"
p="$(free_port)"
pair_case "TCP -u, nothing comes back" "$dir/hello" tcp "$p" "TCP-LISTEN:$p,bind=127.0.0.1,reuseaddr PIPE" "-u - TCP:127.0.0.1:$p"
if python3 -c 'import socket; socket.socket(socket.AF_INET6).bind(("::1", 0))' 2> /dev/null; then
    p="$(free_port)"
    pair_case "TCP6 echo" "$dir/hello" tcp "$p" "TCP6-LISTEN:$p,bind=[::1],reuseaddr PIPE" "- TCP6:[::1]:$p"
fi
p="$(free_port SOCK_DGRAM)"
pair_case "UDP round trip" "$dir/hello" udp "$p" "UDP-LISTEN:$p,bind=127.0.0.1,reuseaddr PIPE" "-t 0.5 - UDP:127.0.0.1:$p"
p="$(free_port SOCK_DGRAM)"
pair_case "UDP-SENDTO to UDP-RECVFROM" "$dir/hello" udp "$p" "UDP-RECVFROM:$p,bind=127.0.0.1 PIPE" "-t 0.5 - UDP-SENDTO:127.0.0.1:$p"
pair_case "unix socket echo" "$dir/hello" unix "$dir/s.sock" "UNIX-LISTEN:$dir/s.sock PIPE" "- UNIX-CONNECT:$dir/s.sock"
pair_case "unix socket with -x dump" "$dir/binary" unix "$dir/s.sock" "UNIX-LISTEN:$dir/s.sock PIPE" "-x - UNIX-CLIENT:$dir/s.sock"
pair_case "abstract socket echo" "$dir/hello" abstract "socat-rs-cmp-$$" "ABSTRACT-LISTEN:socat-rs-cmp-$$ PIPE" "- ABSTRACT-CONNECT:socat-rs-cmp-$$"

if command -v openssl > /dev/null; then
    openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=localhost \
        -addext subjectAltName=DNS:localhost,IP:127.0.0.1 \
        -keyout "$dir/key.pem" -out "$dir/cert.pem" > /dev/null 2>&1
    p="$(free_port)"
    pair_case "TLS echo, verified with cafile" "$dir/hello" tcp "$p" \
        "OPENSSL-LISTEN:$p,bind=127.0.0.1,reuseaddr,cert=$dir/cert.pem,key=$dir/key.pem,verify=0 PIPE" \
        "- OPENSSL:localhost:$p,cafile=$dir/cert.pem" noerr
    p="$(free_port)"
    pair_case "TLS client certificates" "$dir/hello" tcp "$p" \
        "OPENSSL-LISTEN:$p,bind=127.0.0.1,reuseaddr,cert=$dir/cert.pem,key=$dir/key.pem,cafile=$dir/cert.pem PIPE" \
        "- OPENSSL:127.0.0.1:$p,cafile=$dir/cert.pem,cert=$dir/cert.pem,key=$dir/key.pem" noerr
    p="$(free_port)"
    # Only the exit status counts here: the error texts differ (OpenSSL's
    # against rustls's).
    for s in "$ORIG" "$RS"; do
        for c in "$ORIG" "$RS"; do
            "$s" -T 5 "OPENSSL-LISTEN:$p,bind=127.0.0.1,reuseaddr,cert=$dir/cert.pem,key=$dir/key.pem,verify=0" PIPE > /dev/null 2>&1 &
            spid=$!
            servers+=("$spid")
            wait_listen tcp "$p"
            timeout 20 "$c" - "OPENSSL:localhost:$p,cafile=$dir/key.pem" < "$dir/hello" > /dev/null 2>&1
            echo "$?" >> "$dir/tls-codes"
            kill "$spid" 2> /dev/null
            wait "$spid" 2> /dev/null
        done
    done
    codes="$(sort -u "$dir/tls-codes" | tr '\n' ' ')"
    same=no
    [ "$codes" = "1 " ] && same=yes
    report "TLS verify failure exits 1 (4 runs)" "$same" "exit codes: $codes"
fi

echo
echo "cases matched: $pass  differing: $diffs"
echo
echo "Known intentional differences (not run above):"
echo "  - messages name socat-rs; -d texts and error wording differ in places (TLS errors come from rustls)"
echo "  - a child that exits with a failure status always gives exit status 1"
echo "  - fork works on TCP, unix, abstract and TLS listeners only, not UDP"
echo "  - STDIN STDOUT without -u: socat-rs moves data one way only; socat also"
echo "    reads stdout and fails with EBADF when stdout is write-only"
[ "$diffs" -eq 0 ]
