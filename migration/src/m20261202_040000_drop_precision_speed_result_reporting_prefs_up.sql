-- 撤销 T17 的用户级上报开关：上报改由部署配置 results.reporting_enabled 控制。
-- 该表只存用户偏好，没有其他表引用它，删表即可；不导出、不回填既有偏好行。
-- 已按旧版 030000 建过表的库靠本迁移收敛到同一结构。
DROP TABLE IF EXISTS precision_speed_result_reporting_prefs;
