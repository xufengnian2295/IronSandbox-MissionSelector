# NexGen 接入钢铁沙盒：架构摸底与实施路线

> 工作分支：`feature/nexgen-ai-replacement`
> 状态：源码摸底阶段；尚未修改模拟器 AI 行为。

## 目标

1. 保留遭遇战中的「钢铁沙盒 AI」入口，以 NexGen 逻辑替换其简单、中等、困难三档决策。
2. 保留战役中的「添加辅助 AI」功能。该功能新建独立地图所属方；只替换新增辅助 AI 的决策，不接管战役地图原有敌人。
3. 遭遇战与新增辅助 AI 共用同一套 NexGen 决策实现。
4. 不改动原有地图触发器、地编敌军和任务逻辑。

## 钢铁沙盒现有接入点

### 指挥官驱动入口

- `src/sim/commander_bridge.rs` 定义 `CommanderTickFn = fn(&mut Simulation, &RuleSet, &mut FrameEffects<'_>) -> bool`。
- `Simulation::attach_drivers` 将 `SimDrivers.commander` 安装到模拟器。
- `Simulation::run_vera_commanders` 在模拟帧中调用已安装的指挥官驱动。
- `src/headless_scenario/mod.rs::sim_drivers` 当前将该驱动指向 `vera20k_sim_commander::driver()`。
- `src/sim/vera_commander/mod.rs::driver` 返回 `run_vera_commanders`。

因此，首选方案是替换/扩展指挥官驱动的实现，而不是新建第二套与 VERA Commander 并行发令的 AI 调度系统。

### 现有房屋接管机制

- `HouseState::plays_commander()` 判断电脑房屋是否已创建 `vera_commander` 状态。
- `HouseState::play_ai_profile` 会根据所选 AI profile、难度和 `Brain=` 规则决定是否为房屋创建指挥官状态。
- `src/sim/team_script_vm/ai_team_creation.rs` 对使用指挥官的房屋跳过全局固定 AIMD AI 队伍创建，避免旧队伍 AI 与指挥官同时控制同一房屋。
- 「添加辅助 AI」创建房屋时调用 `play_ai_profile`；当前辅助 AI 使用 `AiProfile::Vera` 和 `HouseDifficulty::Hard`，然后注册独立房屋及其联盟关系。

这些机制可作为接管入口的基础，但不能仅把现有 VERA Commander 的函数指针换掉就宣告完成：NexGen 有自己的长期决策状态，需要明确它的保存、重载和初始化策略。

## NexGen 现有结构

NexGen 的 Rust 决策逻辑当前组织为一个二进制 crate（`bot/rust/src/main.rs`），而不是可直接依赖的独立 library crate。

主要层次：

- `brain.rs`：`Brain::plan`、`Plan` 和各项战略/战术子系统。
- `bridge.rs`：NexGen 自己的 `GameState` 周边数据模型、`Snap`、`Order`、`Receipt` 等。
- `live.rs`：实时运行循环；读取游戏快照，建立 `Snap`，调用 `Brain::plan`，执行跨 AI 协同和战术收尾，再发送命令并处理回执。
- `config.rs`、`policy_books.rs`：读取 INI 与生产、反制等 Excel 策略表。
- `nav.rs`、`special.rs`：地图导航、地形/战术扫描及附加信息。

NexGen 的实时模式依赖原红警运行环境：WebSocket 接口（默认端口 14521）、共享内存命令环、原生扩展提供的地图/地形/战术查询，以及命令回执。不能直接把 `Brain::plan` 当成完整 AI：它依赖 `World`、`Snap`、地图导航和后续命令处理。

## 必须完成的适配层

| 适配域 | NexGen 输入/输出 | 钢铁沙盒目标 |
|---|---|---|
| 房屋与玩家 | House、阵营、盟友、经济 | HouseState、外交关系、经济状态 |
| 单位与建筑 | Object、ObjectTypeClass、Factory | Entity、ObjectType、生产设施 |
| 地图与视野 | MapData、矿区、敌情、障碍与地形 | Simulation 地图、战争迷雾、实体可见性、寻路服务 |
| 经济与生产 | 建造/生产意图、工厂队列 | 原生生产状态与合法性检查 |
| 单位指令 | NexGen Order | 钢铁沙盒 Command / CommandEnvelope |
| 命令反馈 | Receipt、Brain::ack / Brain::sent | 模拟器命令受理结果及后续状态观察 |
| 长期记忆 | Brain 内部计时器、任务、库存、路线等状态 | 可保存/重建的每房屋 AI 状态 |

所有命令必须经过钢铁沙盒原生命令合法性检查和确定性模拟流程，不得从 AI 适配层直接修改实体状态。

## 确定性与状态生命周期

钢铁沙盒的模拟器采用确定性帧驱动。NexGen 的决策必须在每个客户端/回放中基于同一份模拟状态产生相同命令。

实施时需要：
- 使用模拟器提供的确定性随机源，不使用系统时间、线程竞态或外部网络结果参与决策。
- 不在模拟帧内依赖外部进程、WebSocket 或 DLL。
- 为每个受控房屋维护独立 Brain 状态。
- 明确新开局、动态新增辅助 AI、读档、回放和房屋被击败时的 Brain 初始化/清理行为。
- 在锁步/回放测试中验证相同输入得到相同命令序列。

## 难度映射

NexGen 的难度不是只改变一个数值；其配置涉及开局、基地发展、单位评分生产、反制生产、部队战术、防御和特殊任务等多套策略表。需要先盘点 NexGen 的通用与 Hard 配置，再将其映射为：

- 简单：NexGen 入门配置
- 中等：NexGen 标准配置
- 困难：NexGen 精英配置

UI 继续显示「钢铁沙盒 AI」和原有三档，不额外增加一个 NexGen AI 选项。具体配置差异应以仓库实际策略表为准，不自行杜撰难度参数。

## 许可与来源说明

- NexGen README 声明其原创部分采用 GNU GPL v3.0，仓库提供 `LICENSE`。
- NexGen README 另有维护者请求：不要将其代码、配置或文档交给 Claude 使用。本移植工作不向 Claude 提供 NexGen 材料。
- 钢铁沙盒源码采用 GPL-3.0-only，并在 `LEGAL.md` 中列有适用于钢铁沙盒原有代码的 GPLv3 Section 7 附加条款。
- 若移植 NexGen 代码，必须保留 NexGen 原版权、许可证和第三方许可声明，并区分哪些附加条款适用于哪部分代码。分发前还需核查组合工程的许可证文件和对应源码交付义务。

## 实施阶段

1. **完成接入边界审计**：定位遭遇战电脑房屋的 profile 设置、辅助 AI 房屋创建、模拟帧驱动和原生命令 API。
2. **拆分 NexGen 决策 crate**：将可复用的决策模块从原二进制入口中拆出；把依赖原生 DLL/共享内存/WebSocket 的部分隔离，先不接入。
3. **实现只读状态适配**：从钢铁沙盒构造 NexGen 决策所需的房屋、单位、工厂、视野和地图快照；先做影子决策，不发命令。
4. **实现命令适配与回执**：将 NexGen 生产、建造、单位指令映射为钢铁沙盒原生命令，并将受理结果反馈给 Brain。
5. **接入两种场景**：遭遇战三档和新增辅助 AI 使用同一个 NexGen 驱动；地图原有敌军保持不变。
6. **验证与调优**：测试经济、生产、寻路、进攻、防守、读档、回放和多 AI 性能。

## 当前明确不做

- 不改战役地图原有敌军或地编触发器。
- 不移植 NexGen 的原生 DLL、共享内存环或外部 WebSocket 控制器。
- 不做心灵终结 MOD 专项适配。
- 不先行修改完整游戏 UI 或引入新的 AI 选项。


## 已核实的难度配置细节

NexGen 的 `bot/rust/src/brain/difficulty.rs` 明确说明：游戏内原生 AI 难度会在大厅信息采集后被归一化；NexGen 自己按大厅座位选择策略表。其 `policy_books.rs` 定义：

- `TIERS = ["Hard", "Normal", "Easy"]`（内部索引顺序为 Hard、Normal、Easy）。
- 每档可读取 `ModeSelect`、`DevMode`、`UnitScore`、`CounterProduction`、`Maneuver`、`SpecialTasks`、`Defense` 七类工作簿。
- 通过 `spawn.ini` 的 `[HouseHandicaps]` / `MultiN` 把电脑座位绑定到对应档位，再加载对应的 `*_Hard.xlsx`、`*_Normal.xlsx`、`*_Easy.xlsx`。

`NexGen.ini [Difficulty]` 还定义了每档的外部经济/规则倍率：
- Easy：初始资金 0.8、单位/建筑强度 0.75，其余列出的倍率为 1；不复制出兵、不跳科技。
- Normal：初始资金、收入、建造速度、强度均为 1；不打折、不复制出兵、不跳科技。
- Hard：资金/收入/建造速度/强度为 1，但折扣为 0，开启复制出兵和无视科技树。

移植时不能把这些规则倍率原样照搬成钢铁沙盒的作弊开关。应先区分“策略档位”（七类工作簿）和“经济/规则 handicap”（初始资金、折扣、复制生产、科技树、强度），再决定哪些适合钢铁沙盒、哪些需要按其现有规则约束执行。尤其 Hard 档的免费生产、复制出兵和跨阵营跳科技，会显著改变平衡，不能悄悄混进普通难度映射。

## 新增的接入边界确认

- 遭遇战的电脑座位由 `normalized_launch_slots` 生成，难度来自每个 opponent 的原生难度字段，profile 来自 `SkirmishLaunchSession::computer_profile`。
- 新增辅助 AI 创建路径明确设置 `AiProfile::Vera`、`HouseDifficulty::Hard`，随后调用 `play_ai_profile`。因此接管辅助 AI 时应在新增辅助 AI 的专用创建标记上启用 NexGen，而不是把所有战役电脑房屋都改成 NexGen。
- 战役地图原有电脑房屋仍按其原生/地图规则创建；本需求不触碰它们。
- `NormalizedSkirmishSlot` 当前包含 `ai_profile`、`difficulty`、`previous_vera` 等字段；遭遇战的接入改动应集中在电脑座位的 profile/driver 绑定处，避免影响真人、观战位和地图任务房屋。


## 驱动与命令执行的进一步核查

钢铁沙盒现有 VERA Commander 的实现路径已经给出了可复用的命令边界：

- 指挥官的 `think(...)` 返回按组排列的 `Vec<Vec<CommandEnvelope>>`。
- 驱动最终调用 `Simulation::apply_house_order_groups(groups, rules, effects)`。
- `CommandEnvelope` 明确将来源标记为 `CommandSender::HouseOrder`，在模拟器里按电脑房屋自己的身份提交命令，走与玩家命令相同的合法性检查。
- 可用命令包括移动、对目标攻击、攻击移动、警戒、部署、生产队列、放置已完成建筑、出售建筑、维修、载客/卸载、占领、超武等。

因此 NexGen 的 `Order` 不能直接透传：它使用的是原版扩展 DLL 的操作码、对象指针和类型数组索引；钢铁沙盒使用稳定实体 ID、`InternedId` 和强类型 `Command`。需要做一张逐操作映射表，并对没有等价命令的动作实现适配或明确暂不支持。

## 每房屋决策状态的保存问题

钢铁沙盒的 VERA `CommanderState` 明确是随房屋保存并参与状态哈希的（`Serialize`、`Deserialize`、`Hash`）。NexGen 的 `Brain` 当前只有 `Default` 派生，不是可直接存档的状态对象；它内部还有多组计时器、任务/路线/库存记忆和 `HashMap`，不能把它放进现有的临时 profiles cache 就算完成。

实现前必须先决定状态生命周期：
1. 最终方案优先让每个 NexGen Brain 的必要战略记忆可保存、可重载，并确保锁步哈希稳定。
2. 对可从当前地图重新计算的缓存（路线、地形索引、对象索引等）不保存，读档后重建。
3. 对真正影响后续决策的记忆（任务进度、生产回执、敌情记忆、计时器等）必须持久化，不能读档时无条件清空。
4. 不可序列化或含浮点缓存的字段要单独设计稳定快照；不能直接对随机迭代顺序的 HashMap 做状态哈希。

这项工作与状态适配、命令适配并列，是移植能否正确支持读档和回放的核心，不应留到最后补救。
