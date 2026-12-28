CREATE INDEX request_expiry ON auth_requests(expires);
CREATE INDEX request_session ON auth_requests(session);
CREATE INDEX token_expiry ON access_tokens(expires);
CREATE INDEX code_expiry ON authorization_codes(expires);
CREATE INDEX code_session ON authorization_codes(session);
CREATE INDEX enrollment_session ON sessions(enrollment);
CREATE INDEX audit_time ON audit_events(at);
