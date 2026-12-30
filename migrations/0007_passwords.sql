-- 선택 기능: 패스키를 쓸 수 없는 기기를 위한 비밀번호 로그인. Argon2id PHC 문자열만 둔다.
CREATE TABLE passwords (
 user_id TEXT PRIMARY KEY NOT NULL REFERENCES users, hash TEXT NOT NULL, changed INTEGER NOT NULL,
 failures INTEGER NOT NULL DEFAULT 0, failed INTEGER
);
