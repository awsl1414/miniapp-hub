-- 只复现 R7 禁止旧待审态的数据库前置，不登记 R7 或模拟其工作流。
ALTER TABLE precision_speed_community_text_posts
    ADD CONSTRAINT ps_community_text_posts_no_pending CHECK (state <> 'pending');
