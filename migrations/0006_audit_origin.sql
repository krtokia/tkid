-- 브라우저에서 온 일에 접속 주소, 브라우저 요약, 덧붙일 말(쓴 패스키 이름 등)을 남긴다.
ALTER TABLE audit_events ADD COLUMN ip TEXT;
ALTER TABLE audit_events ADD COLUMN agent TEXT;
ALTER TABLE audit_events ADD COLUMN detail TEXT;
