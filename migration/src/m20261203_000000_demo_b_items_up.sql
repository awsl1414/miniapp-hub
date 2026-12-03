-- 测试小程序 b 的最小 CRUD 资源。只存本应用自己的条目，不参与任何产品能力。
CREATE TABLE demo_b_items (
    id uuid PRIMARY KEY,
    app_id uuid NOT NULL REFERENCES miniapp_applications (id) ON DELETE CASCADE,
    title text COLLATE "C" NOT NULL CHECK (
        title <> '' AND octet_length(title) <= 320 AND char_length(title) <= 80
    ),
    done boolean NOT NULL DEFAULT false
);
-- 列表按应用读取；同一应用内的条目共享这一索引。
CREATE INDEX demo_b_items_app_id_idx ON demo_b_items (app_id);
