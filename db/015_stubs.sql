-- Development only, removed at integration: placeholders of the functions other parts own, so each
-- part can be tested before the others are merged. The real definitions come in later files.
create or replace function forum.set_post_state(p_post bigint, p_state text) returns void language sql as $$
  update forum.posts set state = p_state where id = p_post $$;
