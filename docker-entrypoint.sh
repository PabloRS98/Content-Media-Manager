#!/bin/sh
set -e

DATA_DIR="${DATA_DIR:-/data}"

# Ensure base directories exist
mkdir -p "$DATA_DIR" "$DATA_DIR/backups" "$DATA_DIR/covers"

# Conditional chown: fast even with thousands of covers, while still fixing
# root-owned files when migrating from a v1.x volume.
if [ "$(stat -c '%u' "$DATA_DIR" 2>/dev/null || echo 0)" != "1000" ]; then
    chown 1000:1000 "$DATA_DIR"
fi

for sub in "$DATA_DIR/backups" "$DATA_DIR/covers"; do
    if [ -d "$sub" ] && [ "$(stat -c '%u' "$sub" 2>/dev/null || echo 0)" != "1000" ]; then
        chown 1000:1000 "$sub"
    fi
done

for f in "$DATA_DIR"/media.db "$DATA_DIR"/media.db-wal "$DATA_DIR"/media.db-shm; do
    if [ -e "$f" ] && [ "$(stat -c '%u' "$f" 2>/dev/null || echo 0)" != "1000" ]; then
        chown 1000:1000 "$f"
    fi
done

exec gosu appuser "$@"
