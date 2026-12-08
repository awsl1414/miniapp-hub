#!/bin/bash
set -euo pipefail
umask 077

# 仅接受本机 PG 17.12 与已经编译的本工作树测试程序。
[[ $(id -u) != 0 && $# == 4 ]]
pg=$(cd "$1" && pwd -P)
lib=$2
wire=$3
logs=$(cd "$4" && pwd -P)
[[ -x $lib && -x $wire && ! -e $logs/db.log ]]
for name in $(compgen -e); do
    case "$name" in
        PG*|*DATABASE_URL*|*DATABASE_URI*|*DB_URL*|*DB_URI*|DATABASE_CONNECTION*) unset "$name";;
    esac
done
unset HTTP_PROXY HTTPS_PROXY ALL_PROXY http_proxy https_proxy all_proxy
export NO_PROXY=127.0.0.1,localhost
[[ $("$pg/postgres" --version) == *' 17.12'* ]]
exec > "$logs/db.log" 2>&1
"$pg/postgres" --version
root=$(mktemp -d /tmp/f1pg.XXXXXXXX)
root=$(cd "$root" && pwd -P)
data=$root/data
sock=$root/s
port= pid=
mkdir -m 700 "$sock" "$root/objects"
export TMPDIR=$root/objects
cleanup() {
    status=$?
    trap - EXIT
    set +e
    if [[ -s $data/postmaster.pid ]]; then
        if [[ -z $pid ]]; then pid=$(head -1 "$data/postmaster.pid"); fi
        "$pg/pg_ctl" -D "$data" -m fast -w stop || status=1
    fi
    if [[ -n $pid ]] && kill -0 "$pid" 2>/dev/null; then
        printf '停止未证实，保留本轮目录: %s\n' "$root"
        exit 1
    fi
    printf 'pid_absent=true\n'
    if [[ -n $port ]]; then
        if /usr/sbin/lsof -nP -iTCP:"$port" -sTCP:LISTEN; then status=1; else printf 'listener_absent=true\n'; fi
        if [[ -e $sock/.s.PGSQL.$port || -e $sock/.s.PGSQL.$port.lock ]]; then status=1; else printf 'socket_absent=true\n'; fi
    fi
    if [[ -f $root/postgres.log ]]; then cp "$root/postgres.log" "$logs/postgres.log"; fi
    rm -rf -- "$root"
    if [[ -e $root ]]; then status=1; else printf 'instance_dir_absent=true\n'; fi
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP

"$pg/initdb" --no-instructions -D "$data" -U postgres --auth-local=trust --auth-host=scram-sha-256 > "$logs/initdb.log" 2>&1
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
printf '%s\n' \
    'local all postgres trust' \
    'host miniapp_hub_test miniapp_hub_test_runner 127.0.0.1/32 scram-sha-256' > "$data/pg_hba.conf"
"$pg/pg_ctl" -D "$data" -l "$root/postgres.log" -o "-p $port -h 127.0.0.1 -k $sock -c unix_socket_permissions=0700" -w start
pid=$(head -1 "$data/postmaster.pid")
kill -0 "$pid"
[[ $(awk 'NR==2' "$data/postmaster.pid") == "$data" && $(awk 'NR==4' "$data/postmaster.pid") == "$port" && $(awk 'NR==5' "$data/postmaster.pid") == "$sock" ]]
[[ $(stat -f '%Lp' "$root") == 700 && $(stat -f '%Lp' "$sock") == 700 && $(stat -f '%Lp' "$data") == 700 && -S $sock/.s.PGSQL.$port ]]
listen=$(/usr/sbin/lsof -a -p "$pid" -nP -iTCP -sTCP:LISTEN)
printf '%s\n' "$listen"
[[ $(awk 'NR>1 {print $9}' <<< "$listen") == "127.0.0.1:$port" ]]
psql=("$pg/psql" -X -v ON_ERROR_STOP=1 -h "$sock" -p "$port" -U postgres)
[[ $("${psql[@]}" -d postgres -Atc "SELECT current_setting('server_version_num')::int=170012 AND current_setting('data_directory')='$data' AND current_setting('hba_file')='$data/pg_hba.conf' AND current_setting('unix_socket_directories')='$sock' AND current_setting('port')='$port' AND current_setting('listen_addresses')='127.0.0.1'") == t ]]
"${psql[@]}" -d postgres -c 'TABLE pg_hba_file_rules'
[[ $("${psql[@]}" -d postgres -Atc "SELECT count(*)=2 AND count(*) FILTER(WHERE error IS NULL AND ((type='local' AND database=ARRAY['all'] AND user_name=ARRAY['postgres'] AND auth_method='trust') OR (type='host' AND database=ARRAY['miniapp_hub_test'] AND user_name=ARRAY['miniapp_hub_test_runner'] AND address='127.0.0.1' AND netmask='255.255.255.255' AND auth_method='scram-sha-256')))=2 FROM pg_hba_file_rules") == t ]]
printf 'verified_pid=%s verified_port=%s verified_data=%s verified_socket=%s\n' "$pid" "$port" "$data" "$sock"
password=$(openssl rand -hex 32)
printf "CREATE ROLE miniapp_hub_test_runner LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOREPLICATION NOBYPASSRLS PASSWORD '%s';\n" "$password" | "${psql[@]}" -d postgres
"${psql[@]}" -d postgres -c 'CREATE DATABASE miniapp_hub_test OWNER postgres'
"${psql[@]}" -d miniapp_hub_test -c 'REVOKE ALL ON DATABASE miniapp_hub_test FROM PUBLIC; REVOKE ALL ON SCHEMA public FROM PUBLIC; GRANT CONNECT, CREATE ON DATABASE miniapp_hub_test TO miniapp_hub_test_runner'
[[ $("${psql[@]}" -d miniapp_hub_test -Atc "SELECT datdba <> 'miniapp_hub_test_runner'::regrole AND has_database_privilege('miniapp_hub_test_runner',datname,'CONNECT') AND has_database_privilege('miniapp_hub_test_runner',datname,'CREATE') AND NOT has_database_privilege('miniapp_hub_test_runner',datname,'TEMP') FROM pg_database WHERE datname=current_database()") == t ]]
printf 'runner_db_owner=false\n'

run() {
    local binary=$1 test=$2 log=$3 list result
    "$binary" --exact "$test" --list > "$logs/$log.list" 2>&1 || return 1
    list=$(grep -Fc "$test: test" "$logs/$log.list") || return 1
    [[ $list == 1 ]] || return 1
    if TEST_DATABASE_URL="postgresql://miniapp_hub_test_runner:$password@127.0.0.1:$port/miniapp_hub_test" \
        "$binary" --exact "$test" --nocapture > "$logs/$log.log" 2>&1; then result=0; else result=$?; fi
    printf '%s status=%s\n' "$test" "$result"
    [[ $result == 0 ]] && grep -Fq 'test result: ok. 1 passed; 0 failed; 0 ignored;' "$logs/$log.log"
}

base=platform::storage::sealing::tests::community
{
    all=0
    for t in reservation_commits_only_with_caller_transaction cancellation_blocks_a_claimed_upload_from_finalizing exact_deadline_and_scope_and_lifecycle revocation_wins_before_the_community_fence real_lock_wait_crosses_session_and_generation_deadlines; do
        run "$lib" "$base::$t" "$t" || { all=1; break; }
    done
    if [[ $all == 0 ]]; then run "$wire" authorized_upload_seal_private_reads_and_revoke f1-regression || all=1; fi
    if [[ $all == 0 ]]; then run "$lib" platform::content_safety::media::wire::avatar_cases::p2_real_upload_review_projection_and_release p2-regression || all=1; fi
    if [[ $all == 0 ]]; then run "$lib" platform::content_safety::media::tests::community_staged_has_no_generic_claim_or_transport_permit m1-gate || all=1; fi
    if [[ $all == 0 ]]; then run "$lib" miniapps::precision_speed::community::workflow::reservation::tests::original_order_empty_replacement_and_concurrent_ninth b3-admission || all=1; fi
    if [[ $all == 0 ]]; then run "$lib" miniapps::precision_speed::community::workflow::topics::tests::b2_workflow_versions_receipts_and_atomic_removal b2-workflow || all=1; fi
    if [[ $all == 0 ]]; then run "$lib" miniapps::precision_speed::community::workflow::topics::tests::b2_workflow_refuses_publication_after_directory_lock_crosses_action_window b2-workflow-clock || all=1; fi
    remaining=$("${psql[@]}" -d miniapp_hub_test -Atc "SELECT count(*) FROM pg_namespace WHERE nspname ~ '^verify_'")
    printf 'remaining_verify_schemas=%s\n' "$remaining"
    objects=$(find "$root/objects" -mindepth 1 | wc -l | tr -d ' ')
    printf 'remaining_object_entries=%s\n' "$objects"
    [[ $remaining == 0 && $objects == 0 && $all == 0 ]]
}
