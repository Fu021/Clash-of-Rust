use crate::{config::Language, messages};
use std::borrow::Cow;

fn legacy_message(message: &str, language: Language) -> Option<&'static str> {
    use crate::config::documents::Recovery;
    for recovery in [
        Recovery::FilesFailed,
        Recovery::RuntimeFailed,
        Recovery::FilesAndRuntimeFailed,
    ] {
        if message == recovery.detail(Language::SimplifiedChinese) {
            return Some(recovery.detail(language));
        }
    }
    Some(match message {
        "内核启动超时，控制接口未就绪" => messages::startup_controller(language),
        "内核启动超时，无法读取运行配置" => messages::startup_configs(language),
        "内核启动超时，代理端口或 TUN 配置未就绪" => {
            messages::startup_listener(language)
        }
        "内核启动超时，直连下载端口未就绪" => messages::startup_direct(language),
        "监听地址已被占用，请检查端口设置" => messages::startup_address(language),
        "内核访问被拒绝，请检查权限" => messages::startup_denied(language),
        "内核意外退出，恢复网络设置失败" => messages::core_exit_restore(language),
        "无法保存内核退出记录" => messages::core_exit_record(language),
        "订阅定时更新失败" => messages::subscription_schedule_error(language),
        "配置提交失败" => messages::profile_commit_error(language),
        "文件访问被拒绝，请检查权限" => messages::profile_file_denied(language),
        "找不到订阅文件" => messages::profile_missing(language),
        "磁盘空间不足" => messages::profile_no_space(language),
        "订阅文件读写失败" => messages::profile_file_io(language),
        "读取订阅文件失败" => messages::profile_read_error(language),
        "订阅校验失败，请检查配置" => messages::profile_invalid(language),
        "请输入有效的网站地址" => messages::network_tool_invalid_website(language),
        "请输入域名或 HTTP/HTTPS 地址" => {
            messages::network_tool_invalid_domain_or_url(language)
        }
        "请输入 HTTP/HTTPS 地址" => messages::network_tool_invalid_url(language),
        "测试地址不支持嵌入用户名密码" => {
            messages::network_tool_url_credentials(language)
        }
        crate::protection::READ_ONLY_NOTICE => {
            "Disable Claude protection first; network changes and updates are locked while protection is active"
        }
        "订阅更新失败，已保留原配置与运行状态" => {
            "Subscription update failed; the previous configuration and running state were retained"
        }
        "订阅定时更新失败，已保留原配置与运行状态" => {
            "Scheduled subscription update failed; the previous configuration and running state were retained"
        }
        "订阅定时更新失败，已保留原配置" => {
            "Scheduled subscription update failed. Previous configuration retained"
        }
        "订阅定时下载失败" => "Scheduled subscription download failed",
        "订阅定时下载失败，已保留原配置与运行状态" => {
            "Scheduled subscription download failed. Configuration and running state retained"
        }
        "全部节点不可达，TUN 仍开启。请更换节点；更新失败后会自动尝试直连。" => {
            "All nodes are unreachable; TUN remains enabled. Choose another node; failed updates will retry using a direct connection."
        }
        "全部节点不可达，系统代理仍开启。请更换节点；更新失败后会自动尝试直连。" => {
            "All nodes are unreachable; system proxy remains enabled. Choose another node; failed updates will retry using a direct connection."
        }
        "订阅格式不兼容，请选择 Mihomo/Clash Meta YAML 订阅" => {
            "Incompatible subscription; use a Mihomo/Clash Meta YAML subscription"
        }
        "订阅服务器返回客户端兼容提示节点，请选择 Mihomo/Clash Meta YAML 订阅" => {
            "The subscription server returned a compatibility notice; use a Mihomo/Clash Meta YAML subscription"
        }
        "订阅下载失败" => "Subscription download failed",
        "订阅下载超时" => "Subscription download timed out",
        "下载响应不完整（HTTP 206）" => "Incomplete download response (HTTP 206)",
        "下载中断或超时" => "Download interrupted or timed out",
        "下载等待响应超时" => "Download response timed out",
        "下载超过 30 秒没有收到数据" => "No download data received for 30 seconds",
        "下载持续低于 32 KiB/s" => "Download stayed below 32 KiB/s",
        "下载速度持续下降" => "Download speed remained low after a drop",
        "检查更新失败" => "Update check failed",
        "下载更新失败" => "Update download failed",
        "更新失败" => "Update failed",
        "当前更新通道没有可安装的版本" => {
            "No installable version on the current update channel"
        }
        "更新通道已改变，请重新检查更新" => {
            "The update channel changed. Check for updates again"
        }
        "桌面客户端已变化，请重新执行更新" => {
            "The desktop client changed. Retry the update"
        }
        "当前平台不支持 Linux 终端安装交接" => {
            "Linux terminal installation handoff is unavailable on this platform"
        }
        "自动启动仅支持终端安装" => {
            "Automatic startup is available only for terminal installations"
        }
        "更新交接失败，已重新启动内核" => {
            "Update handoff failed and the core restarted"
        }
        "更新交接失败，重新启动内核也失败" => {
            "Update handoff failed and the core could not restart"
        }
        "更新交接失败，已保留旧版本" => {
            "Update handoff failed and the previous version was kept"
        }
        "无法创建更新连接" => "Could not create an update connection",
        "更新信息超过大小限制" => "Update information exceeds the size limit",
        "当前客户端版本号无效" => "The current client version is invalid",
        "安装包平台无效" => "Invalid package platform",
        "安装包大小无效" => "Invalid package size",
        "更新地址无效" => "Invalid update URL",
        "更新缓存路径无效" => "Invalid update cache path",
        "发布元数据与校验文件不一致" => {
            "Release metadata does not match the checksum file"
        }
        "更新校验文件格式无效" => "The update checksum file is invalid",
        "安装包大小与发布信息不一致" => "Package size does not match the release",
        "安装包超过预期大小" => "Package exceeds the expected size",
        "安装包大小或 SHA256 校验失败" => "Package size or SHA256 verification failed",
        "无法创建订阅下载连接" => "Could not create the subscription download connection",
        "订阅超过 10 MiB 限制" => "Subscription exceeds the 10 MiB limit",
        "订阅在下载期间已改变，已保留现有配置" => {
            "Subscription changed during download; the existing configuration was retained"
        }
        "订阅已修改，请刷新后重试" => "Subscription changed; refresh and try again",
        "订阅不存在" | "订阅已不存在" => "Subscription no longer exists",
        "已保存的 YAML 不是普通文件" => "The saved YAML is not a regular file",
        "已保存的 YAML 超过大小限制" => "The saved YAML exceeds the size limit",
        "已保存的 YAML 编码无效" => "The saved YAML is not valid UTF-8",
        "无法打开已保存的 YAML" => "Could not open the saved YAML",
        "无法按已保存设置生成运行 YAML" => {
            "Could not generate runtime YAML from the saved settings"
        }
        "无法安全遮盖此 YAML 源码" => "Could not safely redact this YAML document",
        "无法安全遮盖含复杂键的 YAML 源码" => {
            "Could not safely redact YAML with complex keys"
        }
        "源码已变化，请重新打开" => {
            "The source changed. Reopen the document and try again"
        }
        "源码位置无效" => "The source position is invalid",
        "请输入有效的行号或位置" => "Enter a valid line number or position",
        "请输入有效的行号" => "Enter a valid line number",
        "行号必须大于零" => "The line number must be greater than zero",
        "行号超出源码范围" => "The line number is outside the document",
        "请输入不超过 512 字节的搜索词" => "Enter a search term of at most 512 bytes",
        "请输入不超过 512 字节的单行搜索词" => {
            "Enter a single-line search term of at most 512 bytes"
        }
        "tun.route-exclude-address 必须是列表" => messages::tun_exclusion_list(language),
        "tun 必须是配置对象" => messages::tun_mapping(language),
        "tun.mtu 需要在 576 到 65535 之间" => "tun.mtu must be between 576 and 65535",
        "tun.stack 仅支持 system、gvisor 或 mixed" => {
            "tun.stack only supports system, gvisor, or mixed"
        }
        "hosts 必须是配置对象" => "hosts must be a mapping",
        "hosts 不支持 YAML 合并键" => "hosts does not support YAML merge keys",
        "hosts 域名键必须是非空字符串" => "hosts keys must be non-empty strings",
        "hosts 值必须是合法 IP 或非空 IP 列表" => {
            "hosts values must be a valid IP address or a non-empty list of IP addresses"
        }
        "dns.nameserver-policy 不支持 YAML 合并键" => {
            "dns.nameserver-policy does not support YAML merge keys"
        }
        "dns.nameserver-policy 必须是配置对象" => "dns.nameserver-policy must be a mapping",
        "dns.nameserver-policy 键必须是非空字符串" => {
            "dns.nameserver-policy keys must be non-empty strings"
        }
        "dns.nameserver-policy 上游地址不能为空" => {
            "dns.nameserver-policy upstream addresses cannot be empty"
        }
        "dns.nameserver-policy 值必须是字符串或非空字符串列表" => {
            "dns.nameserver-policy values must be a string or a non-empty list of strings"
        }
        "dns.proxy-server-nameserver-policy 不支持 YAML 合并键" => {
            "dns.proxy-server-nameserver-policy does not support YAML merge keys"
        }
        "dns.proxy-server-nameserver-policy 必须是配置对象" => {
            "dns.proxy-server-nameserver-policy must be a mapping"
        }
        "dns.proxy-server-nameserver-policy 键必须是非空字符串" => {
            "dns.proxy-server-nameserver-policy keys must be non-empty strings"
        }
        "dns.proxy-server-nameserver-policy 上游地址不能为空" => {
            "dns.proxy-server-nameserver-policy upstream addresses cannot be empty"
        }
        "dns.proxy-server-nameserver-policy 值必须是字符串或非空字符串列表" => {
            "dns.proxy-server-nameserver-policy values must be a string or a non-empty list of strings"
        }
        "proxy-providers 必须是配置对象" => "proxy-providers must be a mapping",
        "订阅 proxies 必须是节点列表" => "Subscription proxies must be a list",
        "订阅 proxy-groups 必须是策略组列表" => {
            "Subscription proxy-groups must be a list"
        }
        "请先断开 VPN，更改路由排除后再连接" => {
            messages::tun_vpn_disconnect(language)
        }
        "路由排除不能覆盖 VPN 的 DNS 地址或产生超过 1024 条路由" => {
            messages::tun_vpn_limit(language)
        }
        "Mihomo 自动更新间隔应为 0–10080 分钟，0 表示关闭" => {
            "Mihomo auto-update interval must be 0–10080 minutes (0 disables it)"
        }
        "Mihomo 内核正在更新，请稍候" => "Mihomo core update is already in progress",
        "当前平台不支持自动更新 Mihomo 内核" => {
            "Automatic Mihomo core updates are not supported on this platform"
        }
        "尚未下载可同步的新版 Mihomo 内核" => {
            "No downloaded Mihomo core update to sync"
        }
        "已取消内核同步管理员授权，原 TUN 内核保持不变" => {
            "Administrator authorization was cancelled; the existing TUN core was kept"
        }
        "内核程序没有响应" => "The core program did not respond",
        "内核程序无法运行" => "The core program could not run",
        "内核程序无法运行或版本不符" => {
            "The core program could not run or reports another version"
        }
        "尚未下载 Mihomo 内核" => "The Mihomo core is not downloaded yet",
        "无法启动内核" => "Could not start the core",
        "控制端口已被占用" => "The control port is already in use",
        "内核没有响应" => "The core did not respond",
        "内核版本号无效" => "Invalid core version",
        "暂未找到适用于当前平台的 Mihomo 版本" => {
            "No Mihomo version is available for this platform"
        }
        "无法创建 Mihomo 内核目录" => "Could not create the Mihomo core folder",
        "无法安装新版 Mihomo 内核" => "Could not install the new Mihomo core",
        "无法保存 Mihomo 版本记录" => "Could not save the Mihomo version record",
        "Claude 保护需要 Mihomo 内核，请先停用 Oxidepath" => {
            "Claude protection needs the Mihomo core. Switch from Oxidepath first"
        }
        "请先在全局覆写首行添加 # COR: PREVIEW oxidepath 并启用全局覆写" => {
            "Put # COR: PREVIEW oxidepath on the first line of the global override and enable it first"
        }
        "全局覆写已保存，但内核未能切换" => {
            "The global override was saved, but the core could not be switched"
        }
        "无法保存内核版本选择" => "Could not save the core version choice",
        "全局覆写 YAML 格式错误" => "Invalid global override YAML",
        "覆写草稿不是普通文件" => "The override draft is not a regular file",
        "全局覆写不能超过 128 KiB" | "全局覆写不能超过 131072 字节" => {
            "The global override must be at most 128 KiB"
        }
        "全局覆写已被另一客户端修改，请刷新后重试" => {
            "The global override changed in another client. Reopen it and try again"
        }
        "设置已变更，请重新打开全局覆写" => {
            "Settings changed. Reopen the global override and try again"
        }
        "内核拒绝全局覆写，请检查规则和规则集配置" => {
            "The core rejected the global override. Check the rules and rule providers"
        }
        "配置提交失败，已恢复旧配置与订阅信息" => {
            "Could not commit the configuration. The previous configuration and subscription data were restored"
        }
        "尚未打开外部编辑器" => "Open the external editor first",
        "外部草稿仍在变化，请保存并关闭外部编辑器后重试" => {
            "The external draft is still changing. Save and close the editor, then try again"
        }
        "无法打开文本编辑器" => "Could not open the text editor",
        "客户端后台未就绪" => "The client backend is not ready",
        "Claude 保护正在切换" => "Claude protection is changing state",
        "操作过于频繁，请稍后再试" => "Too many requests. Try again shortly",
        "当前不可编辑" => "Editing is currently unavailable",
        "YAML 响应无效" => "The backend returned an invalid YAML response",
        "YAML 请求无效" => "The YAML request is invalid",
        "当前订阅已丢失" => "The current subscription is missing",
        "尚未选择订阅" | "请先选择订阅" => "Select a subscription first",
        "请先选择订阅配置" | "请先导入并选择一个订阅配置" => {
            "Import and select a subscription first"
        }
        "配置名称与来源不能为空" => "Configuration name and source are required",
        "订阅已切换，请重新打开应用规则" => {
            "The subscription changed. Reopen application rules"
        }
        "当前系统不支持按应用指定出口，需要 Android 10 或更新版本" => {
            "Per-app outbound rules require Android 10 or later"
        }
        "应用规则标识无效" => "Invalid application rule ID",
        "规则名称需为 1～40 个字符，不含换行" => {
            "Rule names must contain 1–40 characters without line breaks"
        }
        "请至少选择一个应用" => "Select at least one app",
        "请选择规则组的出口" => "Choose an outbound for the rule group",
        "规则名称已存在，请换一个名称" => {
            "Rule name already exists. Choose another name"
        }
        "部分应用已属于其他规则组，请先编辑原规则组" => {
            "Some apps already belong to another rule group. Edit that group first"
        }
        "应用规则最多 256 条" => "Application rules are limited to 256 entries",
        "应用包名无效" => "Invalid application package name",
        "同一应用只能有一条应用规则" => "Each app can have only one application rule",
        "同一规则组的名称、出口和失效策略必须一致" => {
            "A rule group's name, outbound and fallback policy must match"
        }
        "应用规则目标无效" => "Invalid application rule target",
        "请选择策略组或节点" => "Select a proxy group or node",
        "节点身份无效" => "Invalid node identity",
        "配置无效" => "Invalid configuration",
        "策略组配置无效" => "Invalid proxy group configuration",
        "应用内部策略组名称冲突" => "Internal application proxy group name conflicts",
        "订阅 URL 无效" => "Invalid subscription URL",
        "订阅链接仅支持 HTTP 或 HTTPS" => "Subscription URLs must use HTTP or HTTPS",
        "请输入订阅 URL 或本地 YAML 路径" => {
            "Enter a subscription URL or local YAML path"
        }
        "默认直连配置不能编辑" => "The default direct configuration cannot be edited",
        "默认直连配置不能编辑，或订阅已不存在" => {
            "The default direct configuration cannot be edited, or the subscription no longer exists"
        }
        "默认直连配置不能删除" => "The default direct configuration cannot be deleted",
        "默认配置缺失" => "The default configuration is missing",
        "订阅名称不能为空" => "Subscription name cannot be empty",
        "订阅名称已存在" => "Subscription name already exists",
        "本地配置需要导入文件" => "Import a file for the local configuration",
        "本地配置没有更新地址" => "The local configuration has no update URL",
        "删除订阅失败，原运行配置恢复失败" => {
            "Subscription deletion failed; the previous running configuration could not be restored"
        }
        "删除订阅失败，磁盘恢复也失败" => {
            "Subscription deletion failed and the previous files could not be restored"
        }
        "YAML 配置格式错误" | "本地订阅 YAML 格式错误" => {
            "Invalid YAML configuration"
        }
        "订阅必须是 mihomo YAML 配置，而非节点链接或 Base64 文本" => {
            "The subscription must be a Mihomo YAML configuration"
        }
        "配置中没有 proxies 或 proxy-providers" => {
            "The configuration has no proxies or proxy-providers"
        }
        "订阅 sniffer 必须是配置对象" => "The subscription's sniffer must be a mapping",
        "订阅 sniff 必须是配置对象" => "The subscription's sniff must be a mapping",
        "订阅嗅探协议必须是配置对象" => {
            "The subscription's sniff protocol must be a mapping"
        }
        "订阅 dns 必须是配置对象" => "The subscription's DNS must be a mapping",
        "DNS 配置缺失" => "DNS configuration is missing",
        "fake-ip-filter-mode 必须是字符串" => "fake-ip-filter-mode must be a string",
        "fake-ip-filter 必须是列表" => "fake-ip-filter must be a list",
        "fake-ip-filter 条目必须是字符串" => "fake-ip-filter entries must be strings",
        "不支持的 fake-ip-filter-mode" => "Unsupported fake-ip-filter-mode",
        "rule-providers 必须是配置对象" => "rule-providers must be a mapping",
        "代理集合 override 必须是配置对象" => "Provider override must be a mapping",
        "代理集合 override-expr 必须是列表" => "Provider override-expr must be a list",
        "订阅 rules 必须是规则列表" => "The subscription's rules must be a list",
        "订阅规则必须是字符串" => "Subscription rules must be strings",
        "配置超过 10 MiB 限制" => "Configuration exceeds the 10 MiB limit",
        "设置已被另一客户端修改，请刷新后重试" => {
            "Settings changed in another client; refresh and try again"
        }
        "当前订阅已变化，请返回快捷规则页重新选择" => {
            "The active subscription changed; return to rule shortcuts and select again"
        }
        "订阅已包含此规则，无需重复添加；请返回刷新" => {
            "The subscription already contains this rule; return and refresh"
        }
        "规则已被另一客户端修改，草稿已保留；请刷新并检查修改后重新应用" => {
            "Rules changed in another client; the draft was retained. Refresh and review it before applying"
        }
        "已有相同的启用规则，请修改原规则或调整顺序" => {
            "An identical rule is already enabled; edit it or change its order"
        }
        "规则已变化，请重新选择" => "Rules changed; select again",
        "目标规则已变化，请重新拖动" => "The target rule changed; drag again",
        "只有自定义规则可以停用" => "Only custom rules can be disabled",
        "请先应用或放弃当前规则修改" => {
            "Apply or discard the current rule changes first"
        }
        "未找到规则；使用 rule list 查看稳定 ID" => {
            "Rule not found; use rule list to view stable IDs"
        }
        "规则序号超出范围" => "Rule number is out of range",
        "规则位置超出范围" => "Rule position is out of range",
        "快捷规则只适用于非内置订阅" => {
            "Rule shortcuts require a non-default subscription"
        }
        "未知快捷规则" => "Unknown rule shortcut",
        "订阅原规则只能调整顺序；快捷规则请使用 rule shortcut" => {
            "Subscription rules can only be reordered; use rule shortcut for shortcuts"
        }
        "自定义规则 ID 无效" => "Invalid custom rule ID",
        "未找到自定义规则" => "Custom rule not found",
        "规则应为单行文本，且不超过 8192 字节" => {
            "A rule must be a single line of at most 8192 bytes"
        }
        "规则括号不匹配" => "Rule parentheses do not match",
        "规则类型无效，应使用 DOMAIN、GEOIP、MATCH 等大写类型" => {
            "Invalid rule type; use uppercase types such as DOMAIN, GEOIP, or MATCH"
        }
        "规则格式应为 类型,内容,策略（MATCH 为 MATCH,策略）" => {
            "Use TYPE,CONTENT,POLICY for a rule, or MATCH,POLICY for MATCH"
        }
        "请选择规则策略" => "Select a rule policy",
        "规则内容不能为空" => "Rule content cannot be empty",
        "请先打开规则编辑器" => "Open the rule editor first",
        "逻辑规则等复杂类型请使用规则文本编辑。" => {
            "Use the text editor for logical and other complex rules."
        }
        "自定义规则不能超过 1000 条" => "Custom rules cannot exceed 1,000 entries",
        "插入位置应为正整数" => "The insertion position must be a positive integer",
        "请先开启 DNS 覆盖" => "Enable DNS override first",
        "请先开启 DNS 覆盖，再启用 Fake-IP" => "Enable DNS override before Fake-IP",
        "请先关闭 Claude 保护" => "Disable Claude protection first",
        "正在切换保护，等待接管验证完成" => {
            "Switching protection; waiting for verification"
        }
        "内核未运行，Claude 保护尚未生效" => {
            "The core is not running; Claude protection is not active"
        }
        "TUN 未连接，Claude 保护接管未就绪" => {
            "TUN is not connected; Claude protection is not ready"
        }
        "VPN 授权已取消或失效" => "VPN authorization was cancelled or expired",
        "正在确认保护连接与实时拦截状态" => {
            "Checking the protection connection and live blocking"
        }
        "暂时无法确认保护状态，正在等待重新验证" => {
            "Could not confirm protection status; waiting to retry"
        }
        "控制接口刷新超时" => "Control interface refresh timed out",
        "全部节点复测超时" => "Timed out rechecking all nodes",
        "节点复测失败" => "Node recheck failed",
        "测速失败" => "Speed test failed",
        "后台通知发送失败" => messages::notification_send_failed(language),
        "定时测速失败" => "Scheduled speed test failed",
        "节点状态复测未完成，已保留网络设置" => {
            "Node state recheck did not finish. Network settings retained"
        }
        "读取默认路由失败，网络恢复监控将在下次重试" => {
            "Could not read the default route. Network recovery monitoring will retry"
        }
        "网络变化后 Claude 保护的 TUN 覆盖不完整" => {
            "Claude protection TUN coverage is incomplete after the network changed"
        }
        "网络恢复未完成，将退避重试；保留原订阅与设置" => {
            "Network recovery incomplete. Retrying after a delay. Subscription and settings retained"
        }
        "手动网络刷新未完成" => "Manual network refresh incomplete",
        "网络刷新未完成，部分步骤可能已经生效，请检查状态" => {
            "Network refresh incomplete. Some changes may have applied. Check the current status"
        }
        "当前用户内核未运行" => "The current user's core is not running",
        "内核启动失败" => "Core startup failed",
        "内核已意外停止，请导出诊断后重试启动。" => {
            "The core stopped unexpectedly. Export diagnostics, then try starting it again."
        }
        "下载已取消，缓存清理失败" => "Download cancelled. Cache cleanup failed",
        "保护验证超时" => "Protection verification timed out",
        "确认保护节点超时" => "Timed out checking the protected node",
        "保护节点无效" | "Claude 保护节点无效" => "Invalid Claude protection node",
        "保护服务锁不可用" => "Protection service lock unavailable",
        "无法启动后台保护服务" => "Could not start the background protection service",
        "保护服务不可用" => "Protection service unavailable",
        "保护服务已停止" => "The protection service stopped",
        "保护服务未确认状态切换" => "The protection service did not confirm the change",
        "保护状态不可用" => "Protection status unavailable",
        "保护状态异常" => "Protection status error",
        "订阅已变化，请重新开启保护" => {
            "The subscription changed; enable protection again"
        }
        "VPN 授权入口不可用" => "VPN authorization is unavailable",
        "VPN 授权等待超时" => "VPN authorization timed out",
        "VPN 状态正在切换，请重试" => "The VPN state is changing. Try again.",
        "保护开启失败" => "Failed to enable protection",
        "保护恢复失败" => "Failed to restore protection",
        "关闭保护失败" => "Failed to disable protection",
        "保护切换超时" => "Protection change timed out",
        "保护验证失败" => "Protection verification failed",
        "保护回滚失败" => "Protection rollback failed",
        "无法确认 VPN 启动状态" => "Could not confirm VPN start status",
        "正在等待 Android VPN 服务结束原请求" => {
            "Waiting for the Android VPN service to finish the original request"
        }
        "正在确认当前代理节点…" => "Checking the current proxy node…",
        "正在等待 VPN 授权，当前网络设置保持不变…" => {
            "Waiting for VPN authorization; current network settings are unchanged…"
        }
        "正在关闭旧连接并验证保护节点与加密 DNS…" => {
            "Closing old connections and checking the protected node and encrypted DNS…"
        }
        "正在恢复保护 VPN…" => "Restoring the protected VPN…",
        "恢复原网络状态失败" => "Failed to restore the previous network state",
        "正在恢复原网络状态…" => "Restoring the previous network state…",
        "暂时无法读取保护状态" => "Protection status temporarily unavailable",
        "正在确认 VPN 提交…" => "Confirming the VPN commit…",
        "正在连接保护 VPN…" => "Connecting protected VPN…",
        "Claude 保护已开启" => "Claude protection enabled",
        "保护已保存，实时状态待确认" => "Protection saved; live status unconfirmed",
        "Claude 保护已关闭，VPN 状态待确认" => {
            "Claude protection disabled; VPN state unconfirmed"
        }
        "Claude 保护已关闭，原网络状态已恢复" => {
            "Claude protection disabled; previous network state restored"
        }
        "Claude 保护已关闭" => "Claude protection disabled",
        "控制接口暂不可用，实时拦截未确认；保护规则仍保留。" => {
            "Control interface unavailable; protection rules retained."
        }
        "实时拦截已停止，请重新开启 Claude 保护。" => {
            "Live blocking stopped; restart Claude protection."
        }
        "实时拦截停止" => "Live blocking stopped",
        "异常连接关闭失败" => "Failed to close an unexpected connection",
        "异常连接关闭失败，请检查内核状态。" => {
            "Failed to close an unexpected connection; check the core."
        }
        "连接已处理，但系统通知失败" => {
            "Connection handled; system notification failed"
        }
        "连接已处理，但系统通知任务失败" => {
            "Connection handled; system notification task failed"
        }
        "请先关闭 Claude 保护，再修改 Fake-IP" => {
            "Disable Claude protection before changing Fake-IP"
        }
        "请先关闭 Claude 保护，再编辑排除项" => {
            "Disable Claude protection before editing exclusions"
        }
        "请使用 Claude 保护开关" => "Use the Claude protection switch",
        "当前全局出口为 DIRECT，请先选择代理节点再开启 Claude 保护" => {
            "The global route is DIRECT; select a proxy node before enabling Claude protection"
        }
        "请先选择具体代理节点" | "请选择具体代理节点" => {
            "Select a specific proxy node"
        }
        "当前代理节点不存在" => "The current proxy node no longer exists",
        "Fake-IP 排除项过长" => "Fake-IP exclusion is too long",
        "Fake-IP 排除项只能包含域名、通配符和 . - _ + *" => {
            "Fake-IP exclusions may contain domains, wildcards, and . - _ + *"
        }
        "Fake-IP 排除项格式无效" => "Invalid Fake-IP exclusion",
        "这些排除项已存在" => "These exclusions already exist",
        "未找到排除项，请刷新后重试" => "Exclusion not found; refresh and try again",
        "排除项操作无效" => "Invalid exclusion operation",
        "字号比例应为 80–150%" => "Text scale must be 80–150%",
        "运行模式无效" => "Invalid routing mode",
        "控制端口与代理端口必须非零且不能相同" => {
            "Control and proxy ports must be nonzero and different"
        }
        "局域网共享端口应为 1024–65535" => "The LAN sharing port must be 1024–65535",
        "局域网共享端口不能与混合端口或内部端口相同" => {
            "The LAN sharing port must differ from the mixed port and internal ports"
        }
        "局域网共享用户名应为 1–64 个英文字母、数字或符号，不能包含冒号和空格" => {
            "The LAN sharing username must be 1–64 ASCII letters, digits, or symbols, without colons or spaces"
        }
        "局域网共享密码应为 6–64 个英文字母、数字或符号，不能包含空格" => {
            "The LAN sharing password must be 6–64 ASCII letters, digits, or symbols, without spaces"
        }
        "代理端口必须非零" => "Proxy port must be nonzero",
        "已有客户端使用这个数据目录，请关闭另一个实例" => {
            "Another client is using this data directory; close it first"
        }
        "本机控制端点必须归当前用户所有且仅当前用户可读写" => {
            "The current user must own the local control endpoint and have exclusive read and write access"
        }
        "已有不同配置的 CLI 登录服务，请先从原数据目录移除它" => {
            "A CLI login service is configured for another data directory. Remove it from that directory first"
        }
        "无法读取 CLI 登录自启配置" => {
            "Could not read the CLI login service configuration"
        }
        "无法修改登录启动项" => "Could not change the login startup entry",
        "无法读取设置文件" => "Could not read the settings file",
        "设置文件格式错误" => "Invalid settings file",
        "日志缓冲区不可用" => "Log buffer unavailable",
        "保存窗口状态任务失败" => "Window state save task failed",
        "无法读取本地设置" => "Could not read local settings",
        "本地设置格式错误" => "Invalid local settings",
        "本地设置文件过大" => "The local settings file is too large",
        "节点或策略组缺少名称" => "A node or proxy group is missing its name",
        "节点或策略组名称为空" => "A node or proxy group has an empty name",
        "无法读取订阅索引" => "Could not read the subscription index",
        "订阅索引格式错误" => "Invalid subscription index",
        "订阅索引或设置缺失，但订阅文件仍在；请恢复原文件后重试" => {
            "The subscription index or settings are missing while subscription files remain; restore the original files and try again"
        }
        "订阅索引为空，但订阅文件仍在；请恢复原索引后重试" => {
            "The subscription index is empty while subscription files remain; restore the original index and try again"
        }
        "上次配置提交尚未恢复，请重新启动客户端" => {
            "The previous configuration transaction has not been recovered; restart the client"
        }
        "此设置修改需要重载网络，请使用完整保存入口" => {
            "This change requires reloading the network; use the full save path"
        }
        "系统通知内容无效" => "Invalid system notification",
        "TUN 配置无效" => "Invalid TUN configuration",
        "系统没有 /dev/net/tun，请检查 TUN 驱动；容器或 WSL 需要提供 TUN 设备" => {
            "/dev/net/tun is missing. Check the TUN driver; containers and WSL need access to a TUN device"
        }
        "TUN 设备不是字符设备" => "The TUN device is not a character device",
        "无法访问 /dev/net/tun，请检查设备访问权限" => {
            "Cannot access /dev/net/tun; check device permissions"
        }
        "启动环境禁止获取网络权限，请从系统应用菜单启动客户端" => {
            "This environment blocks network permissions. Launch the client from the system app menu"
        }
        "启动环境限制了 TUN 网络权限，请检查容器或沙箱设置" => {
            "This environment restricts TUN permissions; check container or sandbox settings"
        }
        "无法启动 TUN 授权助手" => "Could not start the TUN authorization helper",
        "无法创建 TUN 会话进程" => messages::macos_tun_spawn_failed(language),
        "无法读取 TUN 会话启动状态" => {
            messages::macos_tun_start_status_unavailable(language)
        }
        "TUN 助手响应无效" => messages::macos_tun_invalid_helper_response(language),
        "TUN 授权未生效，请检查安装助手的网络权限与 DNS 助手" => {
            "TUN authorization did not take effect. Check the installation helper's network permissions and the DNS helper"
        }
        "TUN 授权已取消，当前代理模式保持不变" => {
            "TUN authorization cancelled; proxy mode is unchanged"
        }
        "无法获得 TUN 管理员授权，请检查 polkit 服务及终端认证" => {
            "Could not get administrator authorization for TUN; check polkit and terminal authentication"
        }
        "无法获得 TUN 授权，请检查 polkit 与桌面认证代理" => {
            "Could not authorize TUN; check polkit and the desktop authentication agent"
        }
        "TUN 授权失败" => "TUN authorization failed",
        "已取消系统授权，原设置未改变" => {
            messages::system_authorization_cancelled(language)
        }
        "管理员授权失败" => messages::system_authorization_failed(language),
        "无法启动系统授权" => messages::system_authorization_start_failed(language),
        "系统授权超时，已停止本次操作，请重试" => {
            messages::system_authorization_timed_out(language)
        }
        "DNS 配置无效" => "Invalid DNS configuration",
        "响应没有出口 IP" => "The response did not contain an exit IP address",
        "内核拒绝配置后恢复失败" => {
            "Could not restore the core after it rejected the configuration"
        }
        "内核重载失败" => "Core reload failed",
        "重载后的内核健康检查失败" => "Core health check failed after reload",
        "配置写入失败" => "Could not write the configuration",
        "配置写入失败，磁盘恢复也失败" => {
            "Configuration write failed; disk recovery also failed"
        }
        "配置保存失败，内核恢复也失败" => {
            "Configuration save failed; core recovery also failed"
        }
        "Geo 更新失败" => "Geo update failed",
        "Geo 数据正在更新，请稍候" => messages::geo_update_in_progress(language),
        "Geo 发布缺少 SHA256 校验信息" => messages::geo_release_checksum_missing(language),
        "Geo 发布信息格式无效" => messages::geo_release_information_invalid(language),
        "Geo 数据校验信息无效" => messages::geo_release_verification_invalid(language),
        "Geo 下载源不是官方 HTTPS 发布" => messages::geo_release_source_invalid(language),
        "Geo 发布信息超过大小限制" => messages::geo_release_metadata_too_large(language),
        "GitHub 暂时限制请求，请稍后再试" => {
            messages::update_check_rate_limited(language)
        }
        "内核未通过启动健康检查，请查看日志" => {
            messages::core_startup_health_check_failed(language)
        }
        "无法安全打开安装文件" => messages::linux_install_open_failed_legacy(language),
        "内核启动器不能以 root 运行" => {
            messages::linux_launcher_requires_non_root(language)
        }
        "请使用 DEB 安装的内核启动器" => messages::linux_launcher_requires_deb(language),
        "旧内核权限尚未迁移，请重新授权 TUN" => {
            messages::linux_launcher_legacy_caps_migration(language)
        }
        "Geo 文件已恢复，但内核重新启动失败" => {
            messages::geo_restart_failed(language)
        }
        "Geo 回滚时停止内核失败" => messages::geo_rollback_stop_failed(language),
        "Geo 更新失败，已恢复旧数据" => "Geo update failed; previous data restored",
        "Geo 更新失败，恢复旧文件也失败" => {
            "Geo update failed; previous files could not be restored"
        }
        "Geo 文件已恢复，但旧内核配置重载失败" => {
            "Geo files were restored, but the previous core configuration could not be reloaded"
        }
        "Geo 数据清单缺失" => "Geo data manifest is missing",
        "Geo 数据清单不完整" => "Geo data manifest is incomplete",
        "Geo 数据清单缺少必要文件" => "Geo data manifest is missing a required file",
        "Geo 数据清单格式无效" => "Invalid Geo data manifest",
        "新下载的 Geo 数据无效" => "Downloaded Geo data is invalid",
        "Geo 数据大小与发布信息不一致" => "Geo data size does not match the release",
        "Geo 数据超过预期大小" => "Geo data exceeds the expected size",
        "Geo 数据 SHA256/大小校验失败，已有数据保持不变" => {
            "Geo data SHA256 or size verification failed; existing data was retained"
        }
        "Geo 发布信息获取失败" => "Could not retrieve Geo release information",
        "Geo 下载失败" => "Geo download failed",
        "Geo 更新备份不完整，无法自动恢复" => {
            "Geo update backup is incomplete and cannot be restored automatically"
        }
        "Geo 更新备份无法读取，无法自动恢复" => {
            "Geo update backup cannot be read or restored automatically"
        }
        "Geo 更新备份记录无效，无法自动恢复" => {
            "Geo update backup record is invalid and cannot be restored automatically"
        }
        "Geo 更新备份校验失败，无法自动恢复" => {
            "Geo update backup verification failed and cannot be restored automatically"
        }
        "检测超时" => messages::ip_check_timed_out(language),
        "检测响应不是有效 JSON" => messages::ip_check_invalid_json(language),
        _ => return None,
    })
}

fn localize_routes(message: &str, language: Language) -> Option<String> {
    message
        .split('；')
        .map(|part| {
            let (label, detail) = part.split_once('：')?;
            let route = crate::network::localized_route_label(label, language)?;
            Some(messages::download_route_error(
                language,
                localize(detail, language),
                route,
            ))
        })
        .collect::<Option<Vec<_>>>()
        .map(|parts| parts.join(messages::download_route_error_separator(language)))
}

fn localize_request_target_error(message: &str, language: Language) -> Option<String> {
    for (prefix, label) in [
        ("GitHub API", "GitHub API"),
        ("Geo 发布信息", messages::geo_release_information(language)),
        ("下载", messages::update_check_download(language)),
    ] {
        if let Some(reason) = message.strip_prefix(prefix) {
            let reason = match reason {
                "连接超时" => Some(messages::update_check_connection_timeout(language)),
                "证书校验失败，请检查系统时间或代理证书" => {
                    Some(messages::update_check_certificate_failed(language))
                }
                "域名解析失败" => Some(messages::update_check_dns_failed(language)),
                "代理连接失败" => Some(messages::update_check_proxy_failed(language)),
                "网络连接失败" => Some(messages::update_check_network_failed(language)),
                _ => None,
            };
            if let Some(reason) = reason {
                return Some(messages::update_check_target_reason(
                    language, reason, label,
                ));
            }
        }
    }
    None
}

fn localize_linux_install_error(message: &str, language: Language) -> Option<String> {
    if let Some((head, detail)) = message
        .strip_prefix("无法安全打开安装目录 ")
        .and_then(|rest| {
            rest.strip_suffix("；请检查目录权限（正常应为 root:root 0755）或重新安装 DEB")
        })
        .and_then(|rest| rest.split_once("）："))
        && let Some((path, meta)) = head.split_once("（当前权限 ")
        && let Some((mode, owner)) = meta.split_once("，属主 ")
    {
        return Some(messages::linux_install_dir_open_failed(
            language, detail, mode, owner, path,
        ));
    }
    if let Some((head, detail)) = message
        .strip_prefix("无法安全打开安装文件 ")
        .and_then(|rest| rest.strip_suffix("；请检查文件权限或重新安装 DEB"))
        .and_then(|rest| rest.split_once("）："))
        && let Some((path, meta)) = head.split_once("（当前权限 ")
        && let Some((mode, owner)) = meta.split_once("，属主 ")
    {
        return Some(messages::linux_install_file_open_failed(
            language, detail, mode, owner, path,
        ));
    }
    if let Some((path, detail)) = message
        .strip_prefix("无法安全打开安装路径 ")
        .and_then(|rest| rest.strip_suffix("；请检查路径权限或重新安装 DEB"))
        .and_then(|rest| rest.split_once('：'))
    {
        return Some(messages::linux_install_path_open_failed(
            language, detail, path,
        ));
    }
    if let Some((path, meta)) = message
        .strip_prefix("安装路径 ")
        .and_then(|rest| rest.strip_suffix("），请重新安装 DEB"))
        .and_then(|rest| rest.split_once(" 必须由 root 所有且其他用户不可写（当前权限 "))
        && let Some((mode, owner)) = meta.split_once("，属主 ")
    {
        return Some(messages::linux_install_path_untrusted_owner_or_mode(
            language, mode, owner, path,
        ));
    }
    if let Some(path) = message
        .strip_prefix("安装路径 ")
        .and_then(|rest| rest.strip_suffix(" 的文件类型或硬链接数量无效，请重新安装 DEB"))
    {
        return Some(messages::linux_install_path_invalid_type(language, path));
    }
    None
}

/// Core version errors name the versions involved before their cause.
fn localize_core_version_error(message: &str, language: Language) -> Option<String> {
    let (summary, cause) = match message.split_once(": ") {
        Some((summary, cause)) => (summary, Some(cause)),
        None => (message, None),
    };
    let translated = if let Some(rest) = message.strip_prefix("内核已停止（") {
        let (status, output) = rest.split_once('）')?;
        let status = if status == "等待内核启动超时" {
            "it did not start in time"
        } else {
            status
        };
        return Some(format!("The core stopped ({status}){output}"));
    } else if let Some(rest) = message.strip_prefix("内核拒绝了新配置（") {
        let (status, detail) = rest.split_once("）：")?;
        return Some(format!(
            "The core rejected the new configuration ({status}): {detail}"
        ));
    } else if let Some(rest) = summary.strip_prefix("已下载 Mihomo ") {
        let (tag, current) = rest.split_once("，但未切换；当前固定使用 ")?;
        format!("Downloaded Mihomo {tag} but did not switch; staying on {current}")
    } else if let Some(tag) = summary.strip_prefix("未下载 Mihomo ") {
        format!("Mihomo {tag} is not downloaded")
    } else if let Some(tag) = summary.strip_prefix("无法删除 Mihomo ") {
        format!("Could not delete Mihomo {tag}")
    } else if summary == "更换 TUN 内核失败，已恢复原内核" {
        "Could not replace the TUN core; restored the previous core".to_owned()
    } else if let Some(reason) = summary.strip_prefix("更换 TUN 内核失败，恢复原内核也失败：")
    {
        format!(
            "Could not replace the TUN core or restore the previous core ({})",
            localize(reason, language)
        )
    } else {
        let (tag, detail) = summary.strip_prefix("Mihomo ")?.split_once(' ')?;
        if let Some(previous) = detail.strip_prefix("无法使用，已保留 ") {
            format!("Mihomo {tag} is unusable; kept {previous}")
        } else if let Some(previous) = detail.strip_prefix("启动失败，已恢复 ") {
            format!("Mihomo {tag} failed to start; restored {previous}")
        } else if let Some(rest) = detail.strip_prefix("启动失败，恢复 ") {
            let (previous, reason) = rest.split_once(" 也失败：")?;
            format!(
                "Mihomo {tag} failed to start and {previous} could not be restored ({})",
                localize(reason, language)
            )
        } else if detail == "正在使用，请先切换到其他版本" {
            format!("Mihomo {tag} is in use; switch to another version first")
        } else {
            let minimum = detail
                .strip_prefix("与当前软件不兼容，请选择 ")?
                .strip_suffix(" 或更新的版本")?;
            format!("Mihomo {tag} is incompatible with this app; choose {minimum} or newer")
        }
    };
    Some(match cause {
        Some(cause) => format!("{translated}: {}", localize(cause, language)),
        None => translated,
    })
}

pub fn localize(message: &str, language: Language) -> Cow<'_, str> {
    if language == Language::SimplifiedChinese {
        return Cow::Borrowed(message);
    }
    // Messages about either core differ only in the project's name.
    if message.contains("Oxidepath") {
        if let Some(translated) = legacy_message(message, language) {
            return Cow::Borrowed(translated);
        }
        let translated = localize(&message.replace("Oxidepath", "Mihomo"), language)
            .replace("Mihomo", "Oxidepath");
        return translated.into();
    }
    if let Some((stage, recovery)) = message.split_once(" · ")
        && let (Some(stage), Some(recovery)) = (
            legacy_message(stage, language),
            legacy_message(recovery, language),
        )
    {
        return format!("{stage}. {recovery}").into();
    }
    if let Some(translated) = legacy_message(message, language) {
        return Cow::Borrowed(translated);
    }
    if let Some(translated) = localize_request_target_error(message, language) {
        return translated.into();
    }
    if let Some(translated) = localize_core_version_error(message, language) {
        return translated.into();
    }
    if let Some(translated) = localize_linux_install_error(message, language) {
        return translated.into();
    }
    if let Some(minutes) = message
        .strip_prefix("GitHub 暂时限制请求，请约 ")
        .and_then(|value| value.strip_suffix(" 分钟后再试"))
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|minutes| *minutes > 0)
    {
        return if minutes == 1 {
            messages::update_check_rate_limited_after_one_minute(language).into()
        } else {
            messages::update_check_rate_limited_after_minutes(language, minutes).into()
        };
    }
    if let Some(status) = message.strip_prefix("GitHub 返回 HTTP ").filter(|value| {
        let number = value.split_once(' ').map_or(*value, |(number, _)| number);
        reqwest::StatusCode::from_bytes(number.as_bytes()).is_ok()
    }) {
        return messages::update_check_github_status(language, status).into();
    }
    if let Some(port) = message
        .strip_prefix("端口 ")
        .and_then(|rest| rest.strip_suffix(" 已被占用，设置未改变"))
    {
        return format!("Port {port} is already in use; settings were not changed").into();
    }
    if let Some(status) = message
        .strip_prefix("内核启动后退出：")
        .and_then(|rest| rest.strip_suffix("，请查看日志"))
    {
        return messages::core_exited_after_start(language, status).into();
    }
    if let Some((status, detail)) = message
        .strip_prefix("内核启动后退出（")
        .and_then(|rest| rest.split_once("）："))
    {
        return messages::core_exited_after_start_with_detail(
            language,
            localize(detail, language),
            status,
        )
        .into();
    }
    if let Some(index) = message
        .strip_prefix("tun.route-exclude-address 第 ")
        .and_then(|s| s.strip_suffix(" 项需要 IPv4 或 IPv6 CIDR"))
    {
        return messages::tun_exclusion_cidr(language, index).into();
    }
    if let Some(location) = message.strip_prefix("全局覆写 YAML 格式错误 · ") {
        return format!("Invalid global override YAML · {location}").into();
    }
    if let Some((reason, status)) = message
        .strip_prefix("TUN 会话准备失败：")
        .and_then(|detail| detail.strip_suffix("；请保留网络助手日志"))
        .and_then(|detail| detail.split_once("；子进程状态："))
    {
        match reason {
            "准备内核或通信接口超时" => {
                return messages::macos_tun_ready_timeout(language, status).into();
            }
            "子进程未返回有效就绪回执" => {
                return messages::macos_tun_invalid_ready_receipt(language, status).into();
            }
            _ => {}
        }
    }
    if let Some(detail) = message
        .strip_prefix("TUN 授权助手未就绪：")
        .and_then(|detail| detail.strip_suffix("；请检查安装包与系统日志"))
    {
        return messages::macos_tun_helper_not_ready(language, localize(detail, language)).into();
    }
    if let Some(asset) = message.strip_prefix("Geo 发布缺少 ")
        && crate::geodata::RELEASE_ASSETS
            .iter()
            .any(|(remote, _)| *remote == asset)
    {
        return messages::geo_release_asset_missing(language, asset).into();
    }
    for (prefix, summary) in [
        (
            "订阅服务器返回 HTTP ",
            messages::subscription_http(language),
        ),
        ("更新服务器返回 HTTP ", "The update server returned HTTP"),
        ("安装包下载返回 HTTP ", "Package download returned HTTP"),
    ] {
        if let Some(status) = message.strip_prefix(prefix).filter(|value| {
            let number = value.split_once(' ').map_or(*value, |(number, _)| number);
            reqwest::StatusCode::from_bytes(number.as_bytes()).is_ok()
        }) {
            return format!("{summary} {status}").into();
        }
    }
    if let Some((version, platform)) = message
        .strip_prefix("版本 ")
        .and_then(|value| value.strip_suffix('）'))
        .and_then(|value| value.split_once(" 缺少本平台安装包或校验文件（"))
        && semver::Version::parse(version).is_ok()
        && !platform.is_empty()
        && platform
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-".contains(&byte))
    {
        return format!("Release {version} is missing the package or checksum for {platform}")
            .into();
    }
    if let Some(status) = message
        .strip_prefix("出口 IP 查询未返回有效结果（HTTP ")
        .and_then(|value| value.strip_suffix('）'))
        .filter(|value| reqwest::StatusCode::from_bytes(value.as_bytes()).is_ok())
    {
        return format!("Exit IP lookup returned no valid result (HTTP {status})").into();
    }
    if let Some(body) = message.strip_suffix("（已尝试可用代理和直连）")
        && let Some(details) = localize_routes(body, language)
    {
        return messages::download_route_error_tried_all(language, details).into();
    }
    if let Some(details) = localize_routes(message, language) {
        return details.into();
    }
    for delimiter in ["：", ": "] {
        if let Some((prefix, detail)) = message.split_once(delimiter)
            && let Some(translated) = legacy_message(prefix, language)
        {
            if matches!(prefix, "保护回滚失败" | "无法确认 VPN 启动状态")
                && let Some((reason, external_detail)) = detail.split_once('\n')
            {
                return format!(
                    "{translated}: {}\n{external_detail}",
                    localize(reason, language)
                )
                .into();
            }
            return format!("{translated}: {}", localize(detail, language)).into();
        }
    }
    for (prefix, label) in [
        ("位置应为 1–", "Position"),
        ("插入位置应为 1-", "Insertion position"),
        ("移动位置应为 1-", "Move position"),
    ] {
        if let Some(limit) = message.strip_prefix(prefix)
            && !limit.is_empty()
            && limit.bytes().all(|byte| byte.is_ascii_digit())
        {
            return format!("{label} must be between 1 and {limit}").into();
        }
    }
    for (prefix, label) in [
        ("Fake-IP 排除项最多 ", "Fake-IP exclusions"),
        ("Fake-IP 自定义排除项最多 ", "Custom Fake-IP exclusions"),
    ] {
        if let Some(limit) = message
            .strip_prefix(prefix)
            .and_then(|value| value.strip_suffix(" 个"))
            && !limit.is_empty()
            && limit.bytes().all(|byte| byte.is_ascii_digit())
        {
            return format!("{label} are limited to {limit} entries").into();
        }
    }
    Cow::Borrowed(message)
}

pub fn localize_diagnostic(message: &str, language: Language) -> Cow<'_, str> {
    if language == Language::SimplifiedChinese {
        return Cow::Borrowed(message);
    }
    let (summary, detail) = message
        .split_once(": ")
        .map_or((message, None), |(summary, detail)| (summary, Some(detail)));
    let translated = match summary {
        "当前用户后台未运行" => "The current user's backend is not running",
        "连接当前用户后台超过 5 秒；可用 --offline 保存本地现场" => {
            "Connecting to the current user's backend timed out after 5 seconds (use --offline to save local diagnostics)"
        }
        "无法确定应用数据目录" => "Could not determine the application data directory",
        "本机控制端点文件无效" => "Invalid local control endpoint file",
        "本机控制端点文件过大" => "Local control endpoint file is too large",
        "本机控制协议不兼容，请升级客户端或退出旧版 GUI／cor 后台后重试" => {
            "Incompatible local control protocol. Update the client or quit the older GUI or cor backend, then try again"
        }
        "等待后台退出时读取控制端点失败" => {
            "Could not read the control endpoint while waiting for the backend to exit"
        }
        "等待后台退出超时" => "Timed out waiting for the backend to exit",
        "无法连接本机客户端后台" => "Could not connect to the local client backend",
        "命令超过 8 MiB 限制" => "Command exceeds the 8 MiB limit",
        "无法检查后台的占用锁" => "Could not check the backend lock",
        "后台响应超过 32 MiB 限制" => "Backend response exceeds the 32 MiB limit",
        "单项检测超过 15 秒" => "Probe timed out after 15 seconds",
        "DNS 查询请输入域名，例如 github.com" => {
            "Enter a domain name for DNS lookup, for example github.com"
        }
        "未查到目标地址" => "No addresses found for the target",
        "请输入有效的网站地址"
        | "请输入域名或 HTTP/HTTPS 地址"
        | "请输入 HTTP/HTTPS 地址"
        | "测试地址不支持嵌入用户名密码" => {
            legacy_message(summary, language).unwrap()
        }
        "IP 查询响应过大" => "IP lookup response is too large",
        "IP 查询响应不是有效 UTF-8 文本" => "IP lookup response is not valid UTF-8 text",
        "IP 查询响应不是有效 IP 地址或包含有效 ip 字段的 JSON" => {
            "IP lookup response must be a valid IP address or JSON with a valid ip field"
        }
        _ => {
            if let Some(status) = message
                .strip_prefix("IP 查询返回 HTTP ")
                .and_then(|status| status.strip_suffix("，未获得有效出口地址"))
                && reqwest::StatusCode::from_bytes(status.as_bytes())
                    .is_ok_and(|code| !code.is_success())
            {
                return format!("IP lookup returned HTTP {status} without a valid exit address")
                    .into();
            }
            return localize(message, language);
        }
    };
    match detail {
        Some(detail) => format!("{translated}: {detail}").into(),
        None => Cow::Borrowed(translated),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tun_core_replacement_errors_say_whether_the_previous_core_is_back() {
        for (source, expected) in [
            (
                "更换 TUN 内核失败，已恢复原内核: native error",
                "Could not replace the TUN core; restored the previous core: native error",
            ),
            (
                "更换 TUN 内核失败，恢复原内核也失败：no helper: native error",
                "Could not replace the TUN core or restore the previous core (no helper): native error",
            ),
        ] {
            assert_eq!(localize(source, Language::English), expected);
        }
    }

    #[test]
    fn website_input_errors_use_the_same_messages_in_reports_and_direct_errors() {
        let malformed = crate::probe::diagnostic_url("").unwrap_err();
        let credentials =
            crate::probe::diagnostic_url("https://fixture@example.invalid").unwrap_err();
        for (raw, expected) in [
            (malformed.to_string(), "Enter a valid website address"),
            (credentials.to_string(), "Enter a domain or HTTP/HTTPS URL"),
            (
                credentials.root_cause().to_string(),
                "Test URLs cannot include credentials",
            ),
        ] {
            assert_eq!(localize(&raw, Language::English), expected);
            assert_eq!(localize_diagnostic(&raw, Language::English), expected);
            assert_eq!(localize(&raw, Language::SimplifiedChinese), raw);
        }
    }

    #[test]
    fn actual_configuration_and_rule_errors_follow_the_display_language() {
        let subscription = crate::config::parse_profile("name: example").unwrap_err();
        let rule = crate::rule_manager::parts("DOMAIN,,DIRECT").err().unwrap();
        let malformed_sniffer = crate::config::runtime_config(
            "proxies: []\nsniffer: invalid\n",
            &crate::config::Settings::default(),
        )
        .unwrap_err();
        for (error, expected) in [
            (
                subscription.to_string(),
                "The configuration has no proxies or proxy-providers",
            ),
            (
                malformed_sniffer.to_string(),
                "The subscription's sniffer must be a mapping",
            ),
            (rule.to_string(), "Rule content cannot be empty"),
            (
                "自定义规则不能超过 1000 条".into(),
                "Custom rules cannot exceed 1,000 entries",
            ),
        ] {
            assert_eq!(localize(&error, Language::English), expected);
            assert_eq!(localize(&error, Language::SimplifiedChinese), error);
        }
    }

    #[test]
    fn malformed_subscription_dns_errors_keep_provider_details() {
        for (raw, expected) in [
            (
                "proxies: []\ndns: invalid\n",
                "The subscription's DNS must be a mapping",
            ),
            (
                "proxies: []\ndns: {fake-ip-filter-mode: 42}\n",
                "fake-ip-filter-mode must be a string",
            ),
            (
                "proxies: []\ndns: {fake-ip-filter: invalid}\n",
                "fake-ip-filter must be a list",
            ),
            (
                "proxies: []\ndns: {fake-ip-filter-mode: provider-value}\n",
                "Unsupported fake-ip-filter-mode: provider-value",
            ),
        ] {
            let error = crate::config::runtime_config(raw, &crate::config::Settings::default())
                .unwrap_err()
                .to_string();
            assert_eq!(localize(&error, Language::English), expected);
            assert_eq!(localize(&error, Language::SimplifiedChinese), error);
        }
    }

    #[test]
    fn update_handoff_errors_describe_the_recovery_and_keep_external_details() {
        for (original, translated) in [
            (
                "更新通道已改变，请重新检查更新",
                "The update channel changed. Check for updates again",
            ),
            (
                "更新交接失败，已重新启动内核: native error",
                "Update handoff failed and the core restarted: native error",
            ),
            (
                "更新交接失败，重新启动内核也失败：native error 原文",
                "Update handoff failed and the core could not restart: native error 原文",
            ),
            (
                "更新交接失败，已保留旧版本: native error",
                "Update handoff failed and the previous version was kept: native error",
            ),
        ] {
            assert_eq!(localize(original, Language::English), translated);
            assert_eq!(localize(original, Language::SimplifiedChinese), original);
        }
    }

    #[test]
    fn known_contexts_translate_without_changing_unknown_details() {
        let message = "订阅更新失败，已保留原配置与运行状态：YAML 配置格式错误: 東京；provider";
        assert_eq!(
            localize(message, Language::English),
            "Subscription update failed; the previous configuration and running state were retained: Invalid YAML configuration: 東京；provider"
        );
        assert_eq!(
            localize("provider: 规则内容不能为空；東京", Language::English),
            "provider: 规则内容不能为空；東京"
        );
        for (message, expected) in [
            (
                "尚未下载 Oxidepath 内核",
                "The Oxidepath core is not downloaded yet",
            ),
            (
                "内核已停止（exit status: 3）\nFATAL 配置: port",
                "The core stopped (exit status: 3)\nFATAL 配置: port",
            ),
            (
                "内核拒绝了新配置（400 Bad Request）：{\"message\":\"proxy: x\"}",
                "The core rejected the new configuration (400 Bad Request): {\"message\":\"proxy: x\"}",
            ),
        ] {
            assert_eq!(localize(message, Language::English), expected);
        }
        assert_eq!(
            localize("位置应为 1–12", Language::English),
            "Position must be between 1 and 12"
        );
        for (message, expected) in [
            (
                "订阅索引或设置缺失，但订阅文件仍在；请恢复原文件后重试",
                "The subscription index or settings are missing while subscription files remain; restore the original files and try again",
            ),
            (
                "订阅索引为空，但订阅文件仍在；请恢复原索引后重试",
                "The subscription index is empty while subscription files remain; restore the original index and try again",
            ),
            (
                "上次配置提交尚未恢复，请重新启动客户端",
                "The previous configuration transaction has not been recovered; restart the client",
            ),
            (
                "此设置修改需要重载网络，请使用完整保存入口",
                "This change requires reloading the network; use the full save path",
            ),
            (
                "节点复测失败：全部节点复测超时",
                "Node recheck failed: Timed out rechecking all nodes",
            ),
            (
                "恢复原网络状态失败：保护验证超时",
                "Failed to restore the previous network state: Protection verification timed out",
            ),
        ] {
            assert_eq!(localize(message, Language::English), expected);
            assert_eq!(localize(message, Language::SimplifiedChinese), message);
        }
    }

    #[test]
    fn nested_failures_keep_external_details() {
        for (message, expected) in [
            (
                "Geo 更新失败：Geo 更新失败，已恢复旧数据: 東京；provider",
                "Geo update failed: Geo update failed; previous data restored: 東京；provider",
            ),
            (
                "Geo 更新失败：Geo 发布缺少 geoip.dat",
                "Geo update failed: The Geo release is missing geoip.dat",
            ),
            (
                "Geo 更新失败：Geo 数据校验信息无效",
                "Geo update failed: Invalid Geo verification data",
            ),
            (
                "管理员授权失败：操作系统错误 (-60005)",
                "Administrator authorization failed: 操作系统错误 (-60005)",
            ),
            (
                "已取消系统授权，原设置未改变",
                "System authorization cancelled. Settings were kept.",
            ),
            (
                "订阅定时更新失败，已保留原配置与运行状态：订阅格式不兼容，请选择 Mihomo/Clash Meta YAML 订阅",
                "Scheduled subscription update failed; the previous configuration and running state were retained: Incompatible subscription; use a Mihomo/Clash Meta YAML subscription",
            ),
        ] {
            assert_eq!(localize(message, Language::English), expected);
            assert_eq!(localize(message, Language::SimplifiedChinese), message);
        }
    }

    #[test]
    fn download_route_failures_follow_the_display_language() {
        for (message, expected) in [
            (
                "内核代理：下载响应不完整（HTTP 206）；直连：下载响应不完整（HTTP 206）（已尝试可用代理和直连）",
                "Core proxy: Incomplete download response (HTTP 206); Direct: Incomplete download response (HTTP 206) (tried available proxies and direct connections)",
            ),
            (
                "Geo 更新失败：Geo 发布信息获取失败：系统网络：下载响应不完整（HTTP 206）",
                "Geo update failed: Could not retrieve Geo release information: System network: Incomplete download response (HTTP 206)",
            ),
            (
                "下载更新失败：系统代理：下载中断或超时: 東京",
                "Update download failed: System proxy: Download interrupted or timed out: 東京",
            ),
            (
                "系统代理：安装包下载返回 HTTP 404 Not Found；直连：安装包大小或 SHA256 校验失败（已尝试可用代理和直连）",
                "System proxy: Package download returned HTTP 404 Not Found; Direct: Package size or SHA256 verification failed (tried available proxies and direct connections)",
            ),
        ] {
            assert_eq!(localize(message, Language::English), expected);
            assert_eq!(localize(message, Language::SimplifiedChinese), message);
        }
        let external = "外部提供方：東京；直连：下载响应不完整（HTTP 206）";
        assert_eq!(localize(external, Language::English), external);
    }

    #[test]
    fn protection_errors_translate_only_the_application_prefix() {
        let message = "连接已处理，但系统通知失败：通知已禁用 · example";
        assert_eq!(
            localize(message, Language::English),
            "Connection handled; system notification failed: 通知已禁用 · example"
        );
        assert_eq!(localize(message, Language::SimplifiedChinese), message);
        assert_eq!(
            localize("正在确认保护连接与实时拦截状态", Language::English),
            "Checking the protection connection and live blocking"
        );
    }

    #[test]
    fn platform_permission_failures_keep_operating_system_details() {
        let endpoint = "本机控制端点必须归当前用户所有且仅当前用户可读写";
        assert_eq!(
            localize_diagnostic(endpoint, Language::English),
            localize(endpoint, Language::English)
        );
        assert_ne!(localize(endpoint, Language::English), endpoint);
        let tun = "无法访问 /dev/net/tun，请检查设备访问权限: 系统返回 EPERM";
        assert_eq!(
            localize(tun, Language::English),
            "Cannot access /dev/net/tun; check device permissions: 系统返回 EPERM"
        );
        assert_eq!(localize(tun, Language::SimplifiedChinese), tun);
    }

    #[test]
    fn macos_tun_startup_errors_keep_helper_evidence() {
        for (message, expected) in [
            (
                "TUN 会话准备失败：准备内核或通信接口超时；子进程状态：Ok(None)；请保留网络助手日志",
                "Timed out starting the TUN core or socket. Process status: Ok(None). Keep the network helper logs.",
            ),
            (
                "TUN 会话准备失败：子进程未返回有效就绪回执；子进程状态：Ok(Some(ExitStatus(unix_wait_status(256))))；请保留网络助手日志",
                "The TUN process did not report readiness. Process status: Ok(Some(ExitStatus(unix_wait_status(256)))). Keep the network helper logs.",
            ),
            (
                "无法创建 TUN 会话进程: No such file or directory (os error 2)",
                "Could not start the TUN process: No such file or directory (os error 2)",
            ),
            (
                "TUN 授权助手未就绪：TUN 助手响应无效；请检查安装包与系统日志",
                "The TUN helper is not ready. Invalid response from the TUN helper. Check the installer and system logs.",
            ),
        ] {
            assert_eq!(localize(message, Language::English), expected);
            assert_eq!(localize(message, Language::SimplifiedChinese), message);
        }
    }

    #[test]
    fn github_rate_limits_and_linux_install_errors_follow_the_display_language() {
        for (message, expected) in [
            (
                "Geo 更新失败：Geo 发布信息获取失败：内核代理：GitHub 暂时限制请求，请约 1 分钟后再试；内核直连：GitHub 暂时限制请求，请约 35 分钟后再试",
                "Geo update failed: Could not retrieve Geo release information: Core proxy: GitHub is temporarily rate limiting requests; retry in about 1 minute; Core direct: GitHub is temporarily rate limiting requests; retry in about 35 minutes",
            ),
            (
                "Geo 更新失败：Geo 发布信息获取失败：内核代理：GitHub API连接超时；内核直连：GitHub 返回 HTTP 502 Bad Gateway",
                "Geo update failed: Could not retrieve Geo release information: Core proxy: GitHub API: connection timed out; Core direct: GitHub returned HTTP 502 Bad Gateway",
            ),
            (
                "内核启动后退出：exit status: 1，请查看日志",
                "The core exited after starting: exit status: 1; check the logs",
            ),
            (
                "内核启动后退出（exit status: 1）：无法安全打开安装文件 /opt/clash-of-rust/resources/mihomo（当前权限 0711，属主 0:0）：Permission denied (os error 13)；请检查文件权限或重新安装 DEB",
                "The core exited after starting (exit status: 1): Could not safely open installation file /opt/clash-of-rust/resources/mihomo (mode 0711, owner 0:0): Permission denied (os error 13); check file permissions or reinstall the DEB",
            ),
            (
                "无法安全打开安装目录 /opt（当前权限 0711，属主 0:0）：Permission denied (os error 13)；请检查目录权限（正常应为 root:root 0755）或重新安装 DEB",
                "Could not safely open installation directory /opt (mode 0711, owner 0:0): Permission denied (os error 13); check directory permissions (expected root:root 0755) or reinstall the DEB",
            ),
            (
                "安装路径 /opt/clash-of-rust 必须由 root 所有且其他用户不可写（当前权限 0777，属主 1000:1000），请重新安装 DEB",
                "Installation path /opt/clash-of-rust must be owned by root and not writable by others (mode 0777, owner 1000:1000); reinstall the DEB",
            ),
            (
                "无法安全打开安装文件: Permission denied (os error 13)",
                "Could not safely open installation file: Permission denied (os error 13)",
            ),
        ] {
            assert_eq!(localize(message, Language::English), expected);
            assert_eq!(localize(message, Language::SimplifiedChinese), message);
        }
    }
}
