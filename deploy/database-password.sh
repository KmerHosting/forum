#!/usr/bin/env bash
# A password for the database role forum_app, without writing it in a log of the database:
#   deploy/database-password.sh /root/forum-db-password > /root/forum-role.sql
# The password (64 letters and digits, new each time) goes to the file, mode 0600. The SQL on the
# output holds only its SCRAM verifier, which Postgres stores as it is: run it as the role postgres.
set -Eeuo pipefail
umask 077
file="${1:?usage: database-password.sh <file for the password> > role.sql}"
[[ ! -e "$file" ]] || { echo "$file already exists." >&2; exit 1; }
openssl rand -hex 32 > "$file"
python3 -I -c '
import base64, hashlib, hmac, os, sys
password = open(sys.argv[1]).read().strip().encode()
salt, rounds = os.urandom(16), 4096
salted = hashlib.pbkdf2_hmac("sha256", password, salt, rounds)
key = lambda text: hmac.new(salted, text, hashlib.sha256).digest()
b64 = lambda data: base64.b64encode(data).decode()
stored = hashlib.sha256(key(b"Client Key")).digest()
print(f"alter role forum_app with login password \x27SCRAM-SHA-256${rounds}:{b64(salt)}${b64(stored)}:{b64(key(b"Server Key"))}\x27;")
' "$file"
