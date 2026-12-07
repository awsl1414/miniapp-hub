# Spec Delta

## ADDED Requirements

### Requirement: 榜单与本人成绩列表的游标

匿名榜单与本人成绩列表 SHALL 以 `nextCursor` 返回不透明游标，游标 SHALL NOT 签名；它只记录所属列表与上一页末位置。两个列表的游标 SHALL 不可互换：把榜单游标交给本人列表或反之 SHALL 返回 `422 invalid_input`，无法解码的游标同样返回 `422 invalid_input`。本人成绩列表的游标 SHALL NOT 绑定主体——换账号重放同一游标只按当前会话主体的私存记录续翻，不出现其他主体的行。部署秘密 `settings.products.precision_speed.results_deployment_env` 引用的值 SHALL 只含部署 UUID，不含游标键。

#### Scenario: 榜单翻页

- **WHEN** 匿名榜单返回 `nextCursor`，客户端原样带回请求下一页
- **THEN** 返回 `200`，`items` 从上一页末位置之后开始，不含重复项，`asOfMs` 与首页一致

#### Scenario: 跨列表重放

- **WHEN** 把本人成绩列表的游标交给匿名榜单，或把榜单游标交给本人成绩列表
- **THEN** 返回 `422 invalid_input`，不查询数据

#### Scenario: 换账号重放本人列表游标

- **WHEN** 另一个已登录主体拿着前一个主体的本人列表游标请求 `/me/results`
- **THEN** 返回 `200`，`items` 只含当前主体自己的记录，不出现前一个主体的任何成绩

#### Scenario: 部署秘密不含游标键

- **WHEN** 部署秘密的值为「部署 UUID:游标键 Base64」
- **THEN** 启动以「成绩部署秘密不可用或不是部署 UUID」失败，不回退为派生游标键
