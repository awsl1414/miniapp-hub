CREATE TABLE r7_post_removal_barrier (id integer PRIMARY KEY);
INSERT INTO r7_post_removal_barrier VALUES (1);
CREATE FUNCTION r7_pause_post_removal() RETURNS trigger LANGUAGE plpgsql AS
'BEGIN PERFORM id FROM r7_post_removal_barrier WHERE id = 1 FOR UPDATE;
 RETURN NEW; END';
CREATE TRIGGER r7_pause_post_removal BEFORE UPDATE OF state ON precision_speed_community_text_posts
FOR EACH ROW EXECUTE FUNCTION r7_pause_post_removal();
