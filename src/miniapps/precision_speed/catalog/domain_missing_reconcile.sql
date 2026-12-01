WITH observed AS (
    SELECT * FROM jsonb_to_recordset($7::jsonb)
        AS o(column_name text, host text, port integer, present boolean, impact integer)
), restored AS (
    UPDATE precision_speed_domain_missing AS event
       SET restored_domain_generation = $5, restored_at_ms = $6
      FROM observed AS o
     WHERE o.present AND event.app_id = $1 AND event.wechat_app_id = $2
       AND event.authority = $3 AND event.column_name = o.column_name
       AND event.host = o.host AND event.port = o.port
       AND event.restored_domain_generation IS NULL AND event.last_domain_generation < $5
)
INSERT INTO precision_speed_domain_missing (
    app_id, wechat_app_id, authority, column_name, host, port,
    first_domain_generation, first_missing_at_ms,
    last_catalog_generation, last_domain_generation, last_missing_at_ms, impact
)
SELECT $1, $2, $3, column_name, host, port, $5, $6, $4, $5, $6, impact
  FROM observed WHERE NOT present
ON CONFLICT (app_id, wechat_app_id, authority, column_name, host, port)
    WHERE restored_domain_generation IS NULL
DO UPDATE SET last_catalog_generation = EXCLUDED.last_catalog_generation,
              last_domain_generation = EXCLUDED.last_domain_generation,
              last_missing_at_ms = EXCLUDED.last_missing_at_ms,
              impact = EXCLUDED.impact
WHERE precision_speed_domain_missing.last_domain_generation < EXCLUDED.last_domain_generation;
