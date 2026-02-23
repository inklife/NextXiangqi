import { ref, computed } from 'vue'
import * as api from '../api'

export type Language = 'zh-CN' | 'en' | 'auto'

// 翻译字典
const translations = {
  'zh-CN': {
    // Top bar
    'app.title': 'NextXiangqi',
    'topbar.load': '加载',
    'topbar.edit': '编辑',
    'topbar.analyze': '分析',
    'topbar.stop': '停止',
    'topbar.fenPlaceholder': '输入 FEN 局面...',
    
    // Right panel tabs
    'tabs.board': '局面',
    'tabs.linker': '连线',
    'tabs.engine': '引擎',
    'tabs.openbook': '开局库',
    'tabs.practice': '练盘',
    'tabs.profiles': '方案',
    'tabs.settings': '设置',
    
    // Settings panel tabs
    'settings.linker': '连线',
    'settings.engine': '引擎',
    'settings.openbook': '开局库',
    'settings.autoclick': '续盘',
    'settings.profiles': '方案',
    'settings.more': '更多',
    'settings.language': '语言',
    'settings.about': '关于',
    
    // Language options
    'lang.chinese': '简体中文',
    'lang.english': 'English',
    'lang.auto': '自动',
    
    // Linker settings
    'linker.targetWindow': '目标窗口',
    'linker.selectWindow': '-- 请选择窗口 --',
    'linker.window': '窗口',
    'linker.refresh': '刷新窗口列表',
    'linker.sideToMove': '先后手',
    'linker.myTurnFirst': '我方先手（轮到我走）',
    'linker.myTurnLast': '我方后手（等对方走）',
    'linker.hint.side': '执棋方（红/黑）由 YOLO 识别自动判断',
    'linker.hint.yoloSide': 'YOLO 识别我方：',
    'linker.unrecognized': '未识别',
    'linker.red': '红方',
    'linker.black': '黑方',
    'linker.start': '▶ 开始连线',
    'linker.pause': '⏸ 暂停',
    'linker.resume': '▶ 恢复',
    'linker.stop': '⏹ 停止',
    'linker.currentState': '当前状态：',
    'linker.model': '识别模型',
    'linker.modelLoaded': '已加载',
    'linker.modelNotLoaded': '未加载',
    'linker.scanInterval': '扫描间隔',
    'linker.scanInterval.hint': '每次扫描间隔（毫秒）',
    'linker.moveDelay': '走子延迟',
    'linker.moveDelay.hint': '延迟（毫秒）',
    'linker.modelPath': '模型路径',
    'linker.selectModel': '选择模型',
    'linker.availableModels': '可用模型：',
    'linker.noModels': '未找到模型文件',
    'linker.modelPathHint': '模型文件路径（res/models/ 下）',
    'linker.modelHint': '支持 YOLOv5 / YOLO11 ONNX 格式模型，启动时会自动加载上次使用的模型',
    'linker.captureMode': '截图模式',
    'linker.captureMode.background': '后台截图',
    'linker.captureMode.foreground': '前台截图',
    'linker.mouseMode': '鼠标模式',
    'linker.mouseMode.background': '后台鼠标',
    'linker.mouseMode.foreground': '前台鼠标',
    'linker.clickInterval': '点击间隔 (ms)',
    'linker.moveDelayRange': '走子延迟范围 (ms)',
    'linker.moveDelayMin': '最小',
    'linker.moveDelayMax': '最大',
    'linker.state.idle': '空闲',
    'linker.state.waitingBoard': '等待识别棋盘',
    'linker.state.waitingOpponent': '等待对手走棋',
    'linker.state.analyzing': '引擎分析中',
    'linker.state.moving': '走子中',
    'linker.state.verifying': '验证落子',
    'linker.state.paused': '已暂停',
    'linker.state.error': '错误',
    'linker.confirmFrames': '确认帧数',
    'linker.onnxThreads': 'ONNX 推理线程数',
    'linker.onnxThreadsHint': 'YOLO模型推理使用的CPU线程数，建议设置为CPU核心数（默认自动检测）',
    // 'linker.scanInterval': '扫描间隔 (ms)',
    'linker.scanIntervalHint': '连线截图识别的循环间隔，默认50ms，即20帧每秒',
    'linker.dpiScale': 'DPI 缩放',
    'linker.moveRetry': '落子失败重试',
    'linker.maxRetries': '最大重试次数',
    'linker.failureThreshold': '失败检测次数',
    'linker.antiRepetition': '禁止长打（自动 banmoves）',
    'linker.instantMateMove': '绝杀立即走棋',
    'linker.settingsSaved': '连线设置已保存',
    
    // Engine settings
    'engine.management': '引擎管理',
    'engine.activeEngine': '当前引擎',
    'engine.noEngineSelected': '-- 未选择 --',
    'engine.addEngine': '+ 添加引擎',
    'engine.engineName': '引擎名称',
    'engine.enginePath': '引擎路径',
    'engine.selectEngineFile': '选择引擎文件',
    'engine.availableEngines': '可用引擎：',
    'engine.noEngines': '未找到引擎文件',
    'engine.pathHint': '引擎执行文件路径',
    'engine.add': '添加',
    'engine.cancel': '取消',
    'engine.start': '启动',
    'engine.stop': '停止',
    'engine.remove': '移除',
    'engine.timeControl': '时间控制',
    'engine.moveTime': '固定时长',
    'engine.depth': '固定深度',
    'engine.timeControlHint': '分析时长（毫秒）',
    'engine.depthHint': '搜索深度',
    'engine.multiPv': '多主变',
    'engine.multiPvHint': '显示多条主要变化',
    'engine.threads': '线程数',
    'engine.threadsHint': '引擎使用的线程数',
    'engine.hash': '哈希表',
    'engine.hashHint': '哈希表大小（MB）',
    'engine.engineAdded': '引擎已添加',
    'engine.engineRemoved': '引擎已移除',
    'engine.cannotRemoveLastEngine': '无法删除最后一个引擎',
    'engine.moveTimeMs': '每步时间 (ms)',
    'engine.searchDepth': '搜索深度',
    'engine.outputDelay': '引擎出棋延迟 (ms)',
    'engine.bookDelay': '库棋延迟 (ms)',
    'engine.multiPvCount': 'MultiPV 线路数',
    'engine.infinite': '无限分析',
    'engine.ponderEnabled': '启用后台思考 (Ponder)',
    'engine.fixedTime': '固定时间',
    'engine.fixedDepth': '固定深度',
    
    // Openbook settings
    'openbook.management': '开局库管理',
    'openbook.enabled': '启用开局库',
    'openbook.obkPath': 'OBK 文件路径',
    'openbook.selectObk': '选择 OBK 文件',
    'openbook.availableBooks': '可用开局库：',
    'openbook.noBooks': '未找到 OBK 文件',
    'openbook.pathHint': 'OBK 文件路径（res/openbooks/ 下）',
    'openbook.browseBtn': '浏览...',
    'openbook.save': '保存',
    'openbook.saved': '开局库设置已保存',
    'openbook.selectionStrategy': '选择策略',
    'openbook.strategy.bestScore': '最高分',
    'openbook.strategy.bestWinRate': '最高胜率',
    'openbook.strategy.randomPositive': '正分随机',
    'openbook.strategy.fullRandom': '完全随机',
    'openbook.maxMoves': '最大库招数',
    'openbook.cloudSettings': '云库设置',
    'openbook.cloudDelayMin': '云库延迟最小值 (ms)',
    'openbook.cloudDelayMax': '云库延迟最大值 (ms)',
    'openbook.cloudDelayHint': '云库走子前的随机延迟（默认0=即时走子）',
    'openbook.enableCloud': '启用云库查询',
    'openbook.cloudUrl': '云库 URL',
    
    // Autoclick (Practice) settings
    'autoclick.title': '续盘设置',
    'autoclick.enable': '启用自动续盘',
    'autoclick.hint': '盘面检测失败超过上限，触发续盘',
    'autoclick.threshold': '失败触发上限',
    'autoclick.thresholdHint': '失败次数达到此值时触发续盘',
    'autoclick.configHint': '请先选择窗口，连线后自动选择对应方案配置',
    'autoclick.currentConfig': '当前配置',
    'autoclick.noConfig': '未配置',
    'autoclick.testCapture': '测试抓图',
    'autoclick.xupanRegion': '续盘区域',
    'autoclick.jintuiRegion': '进退区域',
    'autoclick.noImageCaptured': '无抓图',
    'autoclick.testCaptureBtn': '测试抓图',
    'autoclick.detectionInterval': '检测间隔 (ms)',
    'autoclick.matchThreshold': '匹配阈值 (0-1)',
    'autoclick.imageManagement': '棋盘截图管理',
    'autoclick.templatePath': '模板图片路径',
    'autoclick.templatePathPlaceholder': '按钮模板图片路径（png）',
    'autoclick.templatePathHint': '在目标游戏界面截下"再来一局"按钮并保存为 PNG，填写其路径',
    'autoclick.settingsSaved': '自动续盘设置已保存',
    'autoclick.imageManagementHint': '截图后直接按 Ctrl+V 粘贴，图片将自动保存。第一张图片会被用作续盘按钮模板。只需截取续盘按钮的一部分（一个棋子大小的局部图片）即可。',
    'autoclick.template': '模板',
    'autoclick.logTitle': '续盘日志',
    'autoclick.noLogs': '暂无日志',
    
    // Profiles
    'profiles.title': '方案管理',
    'profiles.hint': '自动匹配窗口标题/类名，配置识别区域和自动续盘点击',
    'profiles.addProfile': '+ 新增方案',
    'profiles.editProfile': '编辑方案',
    'profiles.profileName': '方案名称',
    'profiles.windowPattern': '窗口匹配',
    'profiles.windowPatternHint': '用于匹配窗口标题/类名（不区分大小写）',
    'profiles.recognitionRegion': '识别区域 (x,y,w,h)',
    'profiles.xupanCoords': '续盘点击坐标 (x,y)',
    'profiles.jintuiCoords': '进退点击坐标 (x,y)',
    'profiles.save': '保存',
    'profiles.cancel': '取消',
    'profiles.edit': '编辑',
    'profiles.delete': '删除',
    'profiles.profileSaved': '方案已保存',
    'profiles.profileDeleted': '方案已删除',
    'profiles.profileLoaded': '方案已加载',
    'profiles.saveCurrentConfig': '保存当前配置为方案',
    'profiles.savedProfiles': '已保存方案',
    'profiles.noProfiles': '暂无方案',
    'profiles.load': '加载',
    'profiles.namePlaceholder': '方案名称',
    'profiles.enterName': '请输入方案名称',
    
    // Common
    'common.save': '保存',
    'common.cancel': '取消',
    'common.delete': '删除',
    'common.deleted': '已删除',
    'common.load': '加载',
    'common.settingsSaved': '设置已保存',
    
    // About
    'about.title': 'NextXiangqi',
    'about.subtitle': '新一代象棋连线程序',
    'about.version': '版本 0.1.0',
    'about.techStack': 'Tauri 2 + Vue 3 + Rust',
    
    // Status bar
    'status.linker': '连线：',
    'status.engine': '引擎：',
    'status.fen': 'FEN：',
    'status.linker.idle': '空闲',
    'status.linker.scanning': '扫描中',
    'status.linker.waitingOpponent': '等对方',
    'status.linker.paused': '暂停',
    'status.linker.myTurn': '我方走',
    'status.engine.stopped': '未启动',
    'status.engine.ready': '就绪',
    'status.engine.analyzing': '分析中',
    
    // Engine output
    'engineOutput.status': '状态',
    'engineOutput.depth': '深度',
    'engineOutput.score': '分数',
    'engineOutput.speed': '速度',
    'engineOutput.time': '用时',
    'engineOutput.bestMove': '最佳走法: ',
    'engineOutput.ponder': '预测: ',
    'engineOutput.pv': '主要变例',
    'engineOutput.noOutput': '等待引擎输出...',
    'engineOutput.usingBook': '正在使用',
    'engineOutput.mateIn': '杀棋',
    'engineOutput.matedIn': '被杀',
    'engineOutput.idle': '休息中',
    'engineOutput.cloudBook': '云库',
    
    // Board editor
    'boardEditor.title': '棋盘编辑器',
    'boardEditor.sideToMove': '行棋方',
    'boardEditor.red': '红方',
    'boardEditor.black': '黑方',
    'boardEditor.fen': 'FEN',
    'boardEditor.fenPlaceholder': '粘贴 FEN 字符串...',
    'boardEditor.apply': '应用',
    'boardEditor.copy': '复制',
    'boardEditor.quickActions': '快捷操作',
    'boardEditor.initialPosition': '初始局面',
    'boardEditor.clearBoard': '清空棋盘',
    'boardEditor.applyToEngine': '应用到引擎',
    'boardEditor.redPieces': '红方棋子',
    'boardEditor.blackPieces': '黑方棋子',
    'boardEditor.selected': '已选择：点击棋盘放置，右键删除',
    'boardEditor.hint': '点击选择棋子，拖拽移动，右键删除',
    'boardEditor.fenApplied': 'FEN 已应用',
    'boardEditor.fenCopied': 'FEN 已复制',
    'boardEditor.copyFailed': '复制失败',
    'boardEditor.appliedToEngine': '已发送给引擎',
    'boardEditor.cancel': '取消选择',
    
    // Common
    'common.ok': '确定',
    // 'common.cancel': '取消',
    // 'common.save': '保存',
    // 'common.delete': '删除',
    'common.edit': '编辑',
    'common.add': '添加',
    'common.remove': '移除',
    'common.close': '关闭',
    'common.browse': '浏览',
    'common.refresh': '刷新',
    'common.apply': '应用',
    'common.reset': '重置',
    'common.clear': '清空',
    'common.loading': '加载中...',
    'common.success': '成功',
    'common.error': '错误',
    'common.warning': '警告',
    'common.info': '信息',
    
    // Notifications
    'notify.engineAdded': '引擎已添加',
    'notify.engineRemoved': '引擎已删除',
    'notify.copying': '正在复制引擎文件...',
    'notify.copiedEngine': '引擎文件已复制到本地目录',
    'notify.selectWindow': '请先选择目标窗口',
    'notify.linkerStarted': '连线已启动',
    'notify.linkerResumed': '连线已恢复',
    'notify.linkerPaused': '连线已暂停',
    'notify.linkerStopped': '连线已停止',
    'notify.modelLoaded': '模型加载成功',
    'notify.linkerSettingsSaved': '连线设置已保存',
    'notify.onnxThreadsSaved': 'ONNX线程数设置已保存，重新加载模型后生效',
    'notify.settingsSaved': '设置已保存',
    'notify.autoClickSaved': '自动续盘设置已保存',
    'notify.imageSaved': '图片已保存: ',
    'notify.imageDeleted': '图片已删除',
    'notify.imageLoadFailed': '图片加载失败',
    'notify.profileNameRequired': '请输入方案名称',
    'notify.profileSaved': '方案已保存',
    'notify.profileApplied': '方案已加载',
    'notify.profileDeleted': '方案已删除',
    
    // File dialogs
    'dialog.engineFile': '引擎文件',
    
    // Autoclick logs
    'autoclick.log.started': '已启动 - 间隔: {interval}ms, 阈值: {threshold}',
    'autoclick.log.scanning': '正在扫描 (第 {count} 次)...',
    'autoclick.log.found': '✓ 找到匹配 (第 {count} 次) 位置: ({x}, {y})',
    'autoclick.log.notFound': '✗ 未找到匹配 (第 {count} 次)',
    'autoclick.log.clicked': '已点击续盘按钮',
    'autoclick.log.stopped': '已停止 - 共扫描 {scans} 次',
    'autoclick.log.error': '错误: {message}',
  },
  'en': {
    // Top bar
    'app.title': 'NextXiangqi',
    'topbar.load': 'Load',
    'topbar.edit': 'Edit',
    'topbar.analyze': 'Analyze',
    'topbar.stop': 'Stop',
    'topbar.fenPlaceholder': 'Enter FEN position...',
    
    // Right panel tabs
    'tabs.board': 'Board',
    'tabs.linker': 'Connect',
    'tabs.engine': 'Engine',
    'tabs.openbook': 'Opening Book',
    'tabs.practice': 'Practice',
    'tabs.profiles': 'Profiles',
    'tabs.settings': 'Settings',
    
    // Settings panel tabs
    'settings.linker': 'Connect',
    'settings.engine': 'Engine',
    'settings.openbook': 'Opening Book',
    'settings.autoclick': 'Auto Continue',
    'settings.profiles': 'Profiles',
    'settings.more': 'More',
    'settings.language': 'Language',
    'settings.about': 'About',
    
    // Language options
    'lang.chinese': '简体中文',
    'lang.english': 'English',
    'lang.auto': 'Auto',
    
    // Linker settings
    'linker.targetWindow': 'Target Window',
    'linker.selectWindow': '-- Select Window --',
    'linker.window': 'Window',
    'linker.refresh': 'Refresh window list',
    'linker.sideToMove': 'Side to Move',
    'linker.myTurnFirst': 'My turn first (I move)',
    'linker.myTurnLast': 'My turn second (opponent moves)',
    'linker.hint.side': 'Side (Red/Black) is auto-detected by YOLO',
    'linker.hint.yoloSide': 'YOLO detected my side: ',
    'linker.unrecognized': 'Not recognized',
    'linker.red': 'Red',
    'linker.black': 'Black',
    'linker.start': '▶ Start',
    'linker.pause': '⏸ Pause',
    'linker.resume': '▶ Resume',
    'linker.stop': '⏹ Stop',
    'linker.currentState': 'Current state: ',
    'linker.model': 'Recognition Model',
    'linker.modelLoaded': 'Loaded',
    'linker.modelNotLoaded': 'Not loaded',
    'linker.scanInterval': 'Scan Interval',
    'linker.scanInterval.hint': 'Interval between scans (ms)',
    'linker.moveDelay': 'Move Delay',
    'linker.moveDelay.hint': 'Delay (ms)',
    'linker.modelPath': 'Model Path',
    'linker.selectModel': 'Select Model',
    'linker.availableModels': 'Available models: ',
    'linker.noModels': 'No model files found',
    'linker.modelPathHint': 'Model file path (under res/models/)',
    'linker.modelHint': 'Supports YOLOv5 / YOLO11 ONNX format models, automatically loads last used model on startup',
    'linker.captureMode': 'Capture Mode',
    'linker.captureMode.background': 'Background',
    'linker.captureMode.foreground': 'Foreground',
    'linker.mouseMode': 'Mouse Mode',
    'linker.mouseMode.background': 'Background',
    'linker.mouseMode.foreground': 'Foreground',
    'linker.clickInterval': 'Click Interval (ms)',
    'linker.moveDelayRange': 'Move Delay Range (ms)',
    'linker.moveDelayMin': 'Min',
    'linker.moveDelayMax': 'Max',
    'linker.state.idle': 'Idle',
    'linker.state.waitingBoard': 'Waiting for board',
    'linker.state.waitingOpponent': 'Waiting for opponent',
    'linker.state.analyzing': 'Analyzing',
    'linker.state.moving': 'Moving',
    'linker.state.verifying': 'Verifying',
    'linker.state.paused': 'Paused',
    'linker.state.error': 'Error',
    'linker.confirmFrames': 'Confirm Frames',
    'linker.onnxThreads': 'ONNX Inference Threads',
    'linker.onnxThreadsHint': 'CPU threads for YOLO model inference, recommended to set to CPU core count (default: auto-detect)',
    // 'linker.scanInterval': 'Scan Interval (ms)',
    'linker.scanIntervalHint': 'Loop interval for linker screenshot recognition, default 50ms (20fps)',
    'linker.dpiScale': 'DPI Scale',
    'linker.moveRetry': 'Move Failure Retry',
    'linker.maxRetries': 'Max Retries',
    'linker.failureThreshold': 'Failure Detection Count',
    'linker.antiRepetition': 'Prevent Perpetual Check (auto banmoves)',
    'linker.instantMateMove': 'Instant Move on Mate',
    'linker.settingsSaved': 'Linker settings saved',
    
    // Engine settings
    'engine.management': 'Engine Management',
    'engine.activeEngine': 'Active Engine',
    'engine.noEngineSelected': '-- None Selected --',
    'engine.addEngine': '+ Add Engine',
    'engine.engineName': 'Engine Name',
    'engine.enginePath': 'Engine Path',
    'engine.selectEngineFile': 'Select Engine File',
    'engine.availableEngines': 'Available engines: ',
    'engine.noEngines': 'No engine files found',
    'engine.pathHint': 'Engine executable path',
    'engine.add': 'Add',
    'engine.cancel': 'Cancel',
    'engine.start': 'Start',
    'engine.stop': 'Stop',
    'engine.remove': 'Remove',
    'engine.timeControl': 'Time Control',
    'engine.moveTime': 'Fixed Time',
    'engine.depth': 'Fixed Depth',
    'engine.timeControlHint': 'Analysis time (ms)',
    'engine.depthHint': 'Search depth',
    'engine.multiPv': 'Multi PV',
    'engine.multiPvHint': 'Show multiple principal variations',
    'engine.threads': 'Threads',
    'engine.threadsHint': 'Number of threads',
    'engine.hash': 'Hash',
    'engine.hashHint': 'Hash table size (MB)',
    'engine.engineAdded': 'Engine added',
    'engine.engineRemoved': 'Engine removed',
    'engine.cannotRemoveLastEngine': 'Cannot remove the last engine',
    'engine.moveTimeMs': 'Move Time (ms)',
    'engine.searchDepth': 'Search Depth',
    'engine.outputDelay': 'Engine Move Delay (ms)',
    'engine.bookDelay': 'Book Move Delay (ms)',
    'engine.multiPvCount': 'MultiPV Count',
    'engine.infinite': 'Infinite Analysis',
    'engine.ponderEnabled': 'Enable Background Thinking (Ponder)',
    'engine.fixedTime': 'Fixed Time',
    'engine.fixedDepth': 'Fixed Depth',
    
    // Openbook settings
    'openbook.management': 'Opening Book',
    'openbook.enabled': 'Enable Opening Book',
    'openbook.obkPath': 'OBK File Path',
    'openbook.selectObk': 'Select OBK File',
    'openbook.availableBooks': 'Available books: ',
    'openbook.noBooks': 'No OBK files found',
    'openbook.pathHint': 'OBK file path (under res/openbooks/)',
    'openbook.browseBtn': 'Browse...',
    'openbook.save': 'Save',
    'openbook.saved': 'Opening book settings saved',
    'openbook.selectionStrategy': 'Selection Strategy',
    'openbook.strategy.bestScore': 'Best Score',
    'openbook.strategy.bestWinRate': 'Best Win Rate',
    'openbook.strategy.randomPositive': 'Random Positive',
    'openbook.strategy.fullRandom': 'Full Random',
    'openbook.maxMoves': 'Max Book Moves',
    'openbook.cloudSettings': 'Cloud Book Settings',
    'openbook.cloudDelayMin': 'Cloud Delay Min (ms)',
    'openbook.cloudDelayMax': 'Cloud Delay Max (ms)',
    'openbook.cloudDelayHint': 'Random delay before cloud book move (default 0=instant)',
    'openbook.enableCloud': 'Enable cloud book query',
    'openbook.cloudUrl': 'Cloud Book URL',
    
    // Autoclick (Practice) settings
    'autoclick.title': 'Auto Continue',
    'autoclick.enable': 'Enable Auto Continue',
    'autoclick.hint': 'Triggers when board detection fails exceed threshold',
    'autoclick.threshold': 'Failure Threshold',
    'autoclick.thresholdHint': 'Trigger when failures reach this count',
    'autoclick.configHint': 'Select window first, config auto-selected after connection',
    'autoclick.currentConfig': 'Current Config',
    'autoclick.noConfig': 'Not configured',
    'autoclick.testCapture': 'Test Capture',
    'autoclick.xupanRegion': 'Continue Region',
    'autoclick.jintuiRegion': 'Advance/Retreat Region',
    'autoclick.noImageCaptured': 'No image',
    'autoclick.testCaptureBtn': 'Test Capture',
    'autoclick.detectionInterval': 'Detection Interval (ms)',
    'autoclick.matchThreshold': 'Match Threshold (0-1)',
    'autoclick.imageManagement': 'Board Screenshot Management',
    'autoclick.imageManagementHint': 'After screenshot, press Ctrl+V to paste, image will be saved automatically. First image will be used as continue button template. Only need to capture a portion of the continue button (a piece-sized local image).',
    'autoclick.template': 'Template',
    'autoclick.logTitle': 'Auto Continue Log',
    'autoclick.noLogs': 'No logs yet',
    'autoclick.templatePath': 'Template Image Path',
    'autoclick.templatePathPlaceholder': 'Button template image path (png)',
    'autoclick.templatePathHint': 'Capture "Continue" button from game UI and save as PNG, enter its path',
    'autoclick.settingsSaved': 'Auto continue settings saved',
    
    // Profiles
    'profiles.title': 'Profile Management',
    'profiles.hint': 'Auto-match window title/class, configure recognition region and auto-click',
    'profiles.addProfile': '+ Add Profile',
    'profiles.editProfile': 'Edit Profile',
    'profiles.profileName': 'Profile Name',
    'profiles.windowPattern': 'Window Pattern',
    'profiles.windowPatternHint': 'Pattern to match window title/class (case-insensitive)',
    'profiles.recognitionRegion': 'Recognition Region (x,y,w,h)',
    'profiles.xupanCoords': 'Continue Click Coords (x,y)',
    'profiles.jintuiCoords': 'Advance/Retreat Click Coords (x,y)',
    'profiles.save': 'Save',
    'profiles.cancel': 'Cancel',
    'profiles.edit': 'Edit',
    'profiles.delete': 'Delete',
    'profiles.profileSaved': 'Profile saved',
    'profiles.profileDeleted': 'Profile deleted',
    'profiles.profileLoaded': 'Profile loaded',
    'profiles.saveCurrentConfig': 'Save Current Config as Profile',
    'profiles.savedProfiles': 'Saved Profiles',
    'profiles.noProfiles': 'No profiles',
    'profiles.load': 'Load',
    'profiles.namePlaceholder': 'Profile name',
    'profiles.enterName': 'Please enter profile name',
    
    // Common
    'common.save': 'Save',
    'common.cancel': 'Cancel',
    'common.delete': 'Delete',
    'common.load': 'Load',
    'common.settingsSaved': 'Settings saved',
    
    // About
    'about.title': 'NextXiangqi',
    'about.subtitle': 'Next-gen Xiangqi connection program',
    'about.version': 'Version 0.1.0',
    'about.techStack': 'Tauri 2 + Vue 3 + Rust',
    
    // Status bar
    'status.linker': 'Linker: ',
    'status.engine': 'Engine: ',
    'status.fen': 'FEN: ',
    'status.linker.idle': 'Idle',
    'status.linker.scanning': 'Scanning',
    'status.linker.waitingOpponent': 'Waiting',
    'status.linker.paused': 'Paused',
    'status.linker.myTurn': 'My Turn',
    'status.engine.stopped': 'Stopped',
    'status.engine.ready': 'Ready',
    'status.engine.analyzing': 'Analyzing',
    
    // Engine output
    'engineOutput.status': 'Status',
    'engineOutput.depth': 'Depth',
    'engineOutput.score': 'Score',
    'engineOutput.speed': 'Speed',
    'engineOutput.time': 'Time',
    'engineOutput.bestMove': 'Best Move: ',
    'engineOutput.ponder': 'Ponder: ',
    'engineOutput.pv': 'Principal Variation',
    'engineOutput.noOutput': 'Waiting for engine output...',
    'engineOutput.usingBook': 'Using ',
    'engineOutput.mateIn': 'Mate in',
    'engineOutput.matedIn': 'Mated in',
    'engineOutput.idle': 'Idle',
    'engineOutput.cloudBook': 'Cloud Book',
    
    // Board editor
    'boardEditor.title': 'Board Editor',
    'boardEditor.sideToMove': 'Side to Move',
    'boardEditor.red': 'Red',
    'boardEditor.black': 'Black',
    'boardEditor.fen': 'FEN',
    'boardEditor.fenPlaceholder': 'Paste FEN string...',
    'boardEditor.apply': 'Apply',
    'boardEditor.copy': 'Copy',
    'boardEditor.quickActions': 'Quick Actions',
    'boardEditor.initialPosition': 'Initial Position',
    'boardEditor.clearBoard': 'Clear Board',
    'boardEditor.applyToEngine': 'Apply to Engine',
    'boardEditor.redPieces': 'Red Pieces',
    'boardEditor.blackPieces': 'Black Pieces',
    'boardEditor.selected': 'Selected: Click to place, right-click to delete',
    'boardEditor.hint': 'Click to select, drag to move, right-click to delete',
    'boardEditor.fenApplied': 'FEN Applied',
    'boardEditor.fenCopied': 'FEN Copied',
    'boardEditor.copyFailed': 'Copy Failed',
    'boardEditor.appliedToEngine': 'Sent to engine',
    'boardEditor.cancel': 'Deselect',
    
    // Common
    'common.ok': 'OK',
    // 'common.cancel': 'Cancel',
    // 'common.save': 'Save',
    // 'common.delete': 'Delete',
    'common.edit': 'Edit',
    'common.add': 'Add',
    'common.remove': 'Remove',
    'common.close': 'Close',
    'common.browse': 'Browse',
    'common.refresh': 'Refresh',
    'common.apply': 'Apply',
    'common.reset': 'Reset',
    'common.clear': 'Clear',
    'common.loading': 'Loading...',
    'common.success': 'Success',
    'common.error': 'Error',
    'common.warning': 'Warning',
    'common.info': 'Info',
    'common.deleted': 'Deleted',
    
    // Notifications
    'notify.engineAdded': 'Engine added',
    'notify.engineRemoved': 'Engine removed',
    'notify.copying': 'Copying engine file...',
    'notify.copiedEngine': 'Engine file copied to local directory',
    'notify.selectWindow': 'Please select a target window first',
    'notify.linkerStarted': 'Linker started',
    'notify.linkerResumed': 'Linker resumed',
    'notify.linkerPaused': 'Linker paused',
    'notify.linkerStopped': 'Linker stopped',
    'notify.modelLoaded': 'Model loaded successfully',
    'notify.linkerSettingsSaved': 'Linker settings saved',
    'notify.onnxThreadsSaved': 'ONNX threads settings saved, will take effect after reloading model',
    'notify.settingsSaved': 'Settings saved',
    'notify.autoClickSaved': 'Auto continue settings saved',
    'notify.imageSaved': 'Image saved: ',
    'notify.imageDeleted': 'Image deleted',
    'notify.imageLoadFailed': 'Image load failed',
    'notify.profileNameRequired': 'Please enter profile name',
    'notify.profileSaved': 'Profile saved',
    'notify.profileApplied': 'Profile loaded',
    'notify.profileDeleted': 'Profile deleted',
    
    // File dialogs
    'dialog.engineFile': 'Engine File',
    
    // Autoclick logs
    'autoclick.log.started': 'Started - Interval: {interval}ms, Threshold: {threshold}',
    'autoclick.log.scanning': 'Scanning (#{count})...',
    'autoclick.log.found': '✓ Match found (#{count}) at: ({x}, {y})',
    'autoclick.log.notFound': '✗ No match (#{count})',
    'autoclick.log.clicked': 'Continue button clicked',
    'autoclick.log.stopped': 'Stopped - Total scans: {scans}',
    'autoclick.log.error': 'Error: {message}',
  }
}

// 获取系统语言
function getSystemLanguage(): 'zh-CN' | 'en' {
  const lang = navigator.language || (navigator as any).userLanguage
  if (lang && lang.toLowerCase().startsWith('zh')) {
    return 'zh-CN'
  }
  return 'en'
}

// 将 'zh-CN' | 'en' | 'auto' 转换为配置格式
function languageToConfigString(lang: Language): string {
  return lang
}

// 将配置字符串转换为 Language 类型
function configStringToLanguage(str: string): Language {
  if (str === 'zh-CN' || str === 'en' || str === 'auto') {
    return str as Language
  }
  return 'auto' // 默认为自动
}

// 当前选择的语言（自动/中文/英文）
const selectedLanguage = ref<Language>('auto')

// 实际使用的语言（中文/英文）
const actualLanguage = computed<'zh-CN' | 'en'>(() => {
  if (selectedLanguage.value === 'auto') {
    return getSystemLanguage()
  }
  return selectedLanguage.value
})

// 从后端加载语言设置
export async function loadLanguageFromConfig(): Promise<void> {
  try {
    const config = await api.getConfig()
    const lang = configStringToLanguage(config.ui.language)
    selectedLanguage.value = lang
  } catch (err) {
    console.error('Failed to load language from config:', err)
    // 失败时使用自动检测
    selectedLanguage.value = 'auto'
  }
}

// 保存语言设置到后端配置
async function saveLanguageToConfig(lang: Language): Promise<void> {
  try {
    const config = await api.getConfig()
    config.ui.language = languageToConfigString(lang)
    await api.saveConfig(config)
  } catch (err) {
    console.error('Failed to save language to config:', err)
    throw err
  }
}

export function useI18n() {
  const t = (key: string, params?: Record<string, string | number>): string => {
    const lang = actualLanguage.value
    const dict = translations[lang]
    let text = dict[key as keyof typeof dict] || key
    
    // 替换参数 {param}
    if (params) {
      Object.keys(params).forEach(param => {
        text = text.replace(new RegExp(`\\{${param}\\}`, 'g'), String(params[param]))
      })
    }
    
    return text
  }
  
  const setLanguage = async (lang: Language) => {
    selectedLanguage.value = lang
    await saveLanguageToConfig(lang)
  }
  
  return {
    t,
    selectedLanguage,
    actualLanguage,
    setLanguage
  }
}
