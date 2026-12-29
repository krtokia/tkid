-- 관리자가 고른 비밀 있는 RP 만 PKCE 생략을 허용한다(기본은 필수).
-- PKCE 없이 시작한 인가 요청·코드는 challenge 를 빈 문자열로 저장한다.
ALTER TABLE clients ADD COLUMN pkce_optional INTEGER NOT NULL DEFAULT 0;
