CREATE TABLE IF NOT EXISTS hosts(
 serverId TEXT NOT NULL, account TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
 name TEXT NOT NULL, platform TEXT NOT NULL, publicKey TEXT NOT NULL, secretHash TEXT NOT NULL,
 lastSeen INTEGER NOT NULL, PRIMARY KEY(account,serverId), UNIQUE(serverId,secretHash)) STRICT;
