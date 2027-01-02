#![forbid(unsafe_code)]
//! Localization strings for ChipGenie UI (English, Simplified Chinese,
//! Traditional Chinese, Russian, Spanish, Japanese, and Korean).

/// Supported UI languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    En,
    ZhCn,
    ZhTw,
    Ru,
    Es,
    Ja,
    Ko,
}

impl Language {
    pub const ALL: &'static [Language] = &[
        Language::En,
        Language::ZhCn,
        Language::ZhTw,
        Language::Ru,
        Language::Es,
        Language::Ja,
        Language::Ko,
    ];

    /// Return all supported languages with `system_lang` placed first
    /// (preserving the default order for the remaining entries).
    pub fn ordered_for_system(system_lang: Language) -> Vec<Language> {
        let mut out = Vec::with_capacity(Self::ALL.len());
        out.push(system_lang);
        for &lang in Self::ALL {
            if lang != system_lang {
                out.push(lang);
            }
        }
        out
    }

    /// Short serialized identifier stored in user preferences.
    pub const fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::ZhCn => "zh_cn",
            Language::ZhTw => "zh_tw",
            Language::Ru => "ru",
            Language::Es => "es",
            Language::Ja => "ja",
            Language::Ko => "ko",
        }
    }

    /// Parse a saved preference code.
    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim().to_ascii_lowercase().as_str() {
            "en" => Some(Language::En),
            "zh_cn" | "zh-cn" => Some(Language::ZhCn),
            "zh_tw" | "zh-tw" | "zh_hant" | "zh-hant" => Some(Language::ZhTw),
            "ru" => Some(Language::Ru),
            "es" => Some(Language::Es),
            "ja" => Some(Language::Ja),
            "ko" => Some(Language::Ko),
            _ => None,
        }
    }

    /// Detect UI language from an OS locale tag (e.g. `zh_CN.UTF-8`,
    /// `zh-Hant-TW`, `ru_RU.UTF-8`, `es-MX`, `ja_JP.UTF-8`, `ko_KR.UTF-8`).
    /// Falls back to English for unsupported locales.
    pub fn from_locale(locale: &str) -> Self {
        let base = locale
            .split(['.', '@'])
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .replace('_', "-");
        if base.starts_with("zh-tw")
            || base.starts_with("zh-hk")
            || base.starts_with("zh-mo")
            || base.starts_with("zh-hant")
        {
            Language::ZhTw
        } else if base == "zh"
            || base.starts_with("zh-cn")
            || base.starts_with("zh-hans")
            || base.starts_with("zh-sg")
        {
            Language::ZhCn
        } else if base == "ru" || base.starts_with("ru-") {
            Language::Ru
        } else if base == "es" || base.starts_with("es-") {
            Language::Es
        } else if base == "ja" || base.starts_with("ja-") {
            Language::Ja
        } else if base == "ko" || base.starts_with("ko-") {
            Language::Ko
        } else {
            Language::En
        }
    }

    /// Native display name shown inside the language dropdown.
    pub const fn display_name(self) -> &'static str {
        match self {
            Language::En => "English",
            Language::ZhCn => "简体中文",
            Language::ZhTw => "繁體中文",
            Language::Ru => "Русский",
            Language::Es => "Español",
            Language::Ja => "日本語",
            Language::Ko => "한국어",
        }
    }

    pub const fn usb_devices(self) -> &'static str {
        match self {
            Language::En => "USB Devices",
            Language::ZhCn => "USB 设备",
            Language::ZhTw => "USB 裝置",
            Language::Ru => "USB-устройства",
            Language::Es => "Dispositivos USB",
            Language::Ja => "USB デバイス",
            Language::Ko => "USB 장치",
        }
    }

    pub const fn refresh(self) -> &'static str {
        match self {
            Language::En => "Refresh",
            Language::ZhCn => "刷新",
            Language::ZhTw => "重新整理",
            Language::Ru => "Обновить",
            Language::Es => "Actualizar",
            Language::Ja => "更新",
            Language::Ko => "새로 고침",
        }
    }

    pub const fn auto_refresh(self) -> &'static str {
        match self {
            Language::En => "Auto",
            Language::ZhCn => "自动刷新",
            Language::ZhTw => "自動重新整理",
            Language::Ru => "Авто",
            Language::Es => "Auto",
            Language::Ja => "自動更新",
            Language::Ko => "자동",
        }
    }

    pub const fn device_info(self) -> &'static str {
        match self {
            Language::En => "Device Info",
            Language::ZhCn => "设备信息",
            Language::ZhTw => "裝置資訊",
            Language::Ru => "Сведения об устройстве",
            Language::Es => "Info del dispositivo",
            Language::Ja => "デバイス情報",
            Language::Ko => "장치 정보",
        }
    }

    pub const fn no_usb_devices(self) -> &'static str {
        match self {
            Language::En => "No USB devices found",
            Language::ZhCn => "未检测到 USB 设备",
            Language::ZhTw => "未偵測到 USB 裝置",
            Language::Ru => "USB-устройства не найдены",
            Language::Es => "No se encontraron dispositivos USB",
            Language::Ja => "USB デバイスが見つかりません",
            Language::Ko => "USB 장치를 찾을 수 없습니다",
        }
    }

    pub const fn prompt_select_tree(self) -> &'static str {
        match self {
            Language::En => "Select a USB device from the list.",
            Language::ZhCn => "请从左侧列表选择一个 USB 设备。",
            Language::ZhTw => "請從左側清單選擇一個 USB 裝置。",
            Language::Ru => "Выберите USB-устройство в списке.",
            Language::Es => "Seleccione un dispositivo USB de la lista.",
            Language::Ja => "リストから USB デバイスを選択してください。",
            Language::Ko => "목록에서 USB 장치를 선택하세요.",
        }
    }

    pub fn probing(self, label: &str) -> String {
        match self {
            Language::En => format!("Probing {label}..."),
            Language::ZhCn => format!("正在检测 {label}..."),
            Language::ZhTw => format!("正在偵測 {label}..."),
            Language::Ru => format!("Опрос {label}..."),
            Language::Es => format!("Analizando {label}..."),
            Language::Ja => format!("{label} を検出中..."),
            Language::Ko => format!("{label} 검색 중..."),
        }
    }

    pub fn bus_label(self, bus: &str) -> String {
        match self {
            Language::En => format!("Bus {bus}"),
            Language::ZhCn => format!("总线 {bus}"),
            Language::ZhTw => format!("匯流排 {bus}"),
            Language::Ru => format!("Шина {bus}"),
            Language::Es => format!("Bus {bus}"),
            Language::Ja => format!("バス {bus}"),
            Language::Ko => format!("버스 {bus}"),
        }
    }

    // Category titles
    pub const fn cat_device(self) -> &'static str {
        match self {
            Language::En => "Device",
            Language::ZhCn => "设备信息",
            Language::ZhTw => "裝置資訊",
            Language::Ru => "Устройство",
            Language::Es => "Dispositivo",
            Language::Ja => "デバイス",
            Language::Ko => "장치",
        }
    }

    pub const fn cat_scsi(self) -> &'static str {
        match self {
            Language::En => "SCSI Inquiry",
            Language::ZhCn => "SCSI 查询",
            Language::ZhTw => "SCSI 查詢",
            Language::Ru => "Запрос SCSI",
            Language::Es => "Consulta SCSI",
            Language::Ja => "SCSI クエリ",
            Language::Ko => "SCSI 조회",
        }
    }

    pub const fn cat_controller(self) -> &'static str {
        match self {
            Language::En => "Controller",
            Language::ZhCn => "主控信息",
            Language::ZhTw => "主控資訊",
            Language::Ru => "Контроллер",
            Language::Es => "Controlador",
            Language::Ja => "コントローラー",
            Language::Ko => "컨트롤러",
        }
    }

    pub fn cat_flash(self, index: Option<usize>) -> String {
        match (self, index) {
            (Language::En, None) => "Flash".to_string(),
            (Language::En, Some(n)) => format!("Flash {n}"),
            (Language::ZhCn, None) => "闪存信息".to_string(),
            (Language::ZhCn, Some(n)) => format!("闪存 {n}"),
            (Language::ZhTw, None) => "快閃記憶體資訊".to_string(),
            (Language::ZhTw, Some(n)) => format!("快閃記憶體 {n}"),
            (Language::Ru, None) => "Флеш-память".to_string(),
            (Language::Ru, Some(n)) => format!("Флеш-память {n}"),
            (Language::Es, None) => "Memoria Flash".to_string(),
            (Language::Es, Some(n)) => format!("Memoria Flash {n}"),
            (Language::Ja, None) => "フラッシュメモリ".to_string(),
            (Language::Ja, Some(n)) => format!("フラッシュメモリ {n}"),
            (Language::Ko, None) => "플래시 메모리".to_string(),
            (Language::Ko, Some(n)) => format!("플래시 메모리 {n}"),
        }
    }

    pub const fn cat_diagnostics(self) -> &'static str {
        match self {
            Language::En => "Diagnostics",
            Language::ZhCn => "诊断信息",
            Language::ZhTw => "診斷資訊",
            Language::Ru => "Диагностика",
            Language::Es => "Diagnóstico",
            Language::Ja => "診断",
            Language::Ko => "진단",
        }
    }

    // Field labels
    pub const fn description(self) -> &'static str {
        match self {
            Language::En => "Description",
            Language::ZhCn => "设备描述",
            Language::ZhTw => "裝置描述",
            Language::Ru => "Описание",
            Language::Es => "Descripción",
            Language::Ja => "説明",
            Language::Ko => "설명",
        }
    }

    pub const fn device_type(self) -> &'static str {
        match self {
            Language::En => "Device Type",
            Language::ZhCn => "设备类型",
            Language::ZhTw => "裝置類型",
            Language::Ru => "Тип устройства",
            Language::Es => "Tipo de dispositivo",
            Language::Ja => "デバイスの種類",
            Language::Ko => "장치 유형",
        }
    }

    pub const fn usb_version(self) -> &'static str {
        match self {
            Language::En => "USB Version",
            Language::ZhCn => "协议版本",
            Language::ZhTw => "通訊協定版本",
            Language::Ru => "Версия USB",
            Language::Es => "Versión USB",
            Language::Ja => "USB バージョン",
            Language::Ko => "USB 버전",
        }
    }

    pub const fn speed(self) -> &'static str {
        match self {
            Language::En => "Speed",
            Language::ZhCn => "当前速度",
            Language::ZhTw => "目前速度",
            Language::Ru => "Скорость",
            Language::Es => "Velocidad",
            Language::Ja => "速度",
            Language::Ko => "속도",
        }
    }

    pub const fn max_current(self) -> &'static str {
        match self {
            Language::En => "Max Current",
            Language::ZhCn => "最大电流",
            Language::ZhTw => "最大電流",
            Language::Ru => "Макс. ток",
            Language::Es => "Corriente máx.",
            Language::Ja => "最大電流",
            Language::Ko => "최대 전류",
        }
    }

    pub const fn usb_device_id(self) -> &'static str {
        match self {
            Language::En => "USB Device ID",
            Language::ZhCn => "USB 设备 ID",
            Language::ZhTw => "USB 裝置 ID",
            Language::Ru => "ID устройства USB",
            Language::Es => "ID de dispositivo USB",
            Language::Ja => "USB デバイス ID",
            Language::Ko => "USB 장치 ID",
        }
    }

    pub const fn serial_number(self) -> &'static str {
        match self {
            Language::En => "Serial Number",
            Language::ZhCn => "序列号",
            Language::ZhTw => "序號",
            Language::Ru => "Серийный номер",
            Language::Es => "Número de serie",
            Language::Ja => "シリアル番号",
            Language::Ko => "일련번호",
        }
    }

    pub const fn device_vendor(self) -> &'static str {
        match self {
            Language::En => "Device Vendor",
            Language::ZhCn => "设备厂商",
            Language::ZhTw => "裝置廠商",
            Language::Ru => "Производитель устройства",
            Language::Es => "Fabricante del dispositivo",
            Language::Ja => "デバイスベンダー",
            Language::Ko => "장치 제조업체",
        }
    }

    pub const fn device_name(self) -> &'static str {
        match self {
            Language::En => "Device Name",
            Language::ZhCn => "设备名称",
            Language::ZhTw => "裝置名稱",
            Language::Ru => "Имя устройства",
            Language::Es => "Nombre del dispositivo",
            Language::Ja => "デバイス名",
            Language::Ko => "장치 이름",
        }
    }

    pub const fn device_revision(self) -> &'static str {
        match self {
            Language::En => "Device Revision",
            Language::ZhCn => "设备版本",
            Language::ZhTw => "裝置版本",
            Language::Ru => "Ревизия устройства",
            Language::Es => "Revisión del dispositivo",
            Language::Ja => "デバイスリビジョン",
            Language::Ko => "장치 리비전",
        }
    }

    pub const fn manufacturer(self) -> &'static str {
        match self {
            Language::En => "Manufacturer",
            Language::ZhCn => "厂商",
            Language::ZhTw => "製造商",
            Language::Ru => "Производитель",
            Language::Es => "Fabricante",
            Language::Ja => "メーカー",
            Language::Ko => "제조사",
        }
    }

    pub const fn product_model(self) -> &'static str {
        match self {
            Language::En => "Product Model",
            Language::ZhCn => "产品型号",
            Language::ZhTw => "產品型號",
            Language::Ru => "Модель продукта",
            Language::Es => "Modelo del producto",
            Language::Ja => "製品モデル",
            Language::Ko => "제품 모델",
        }
    }

    pub const fn product_revision(self) -> &'static str {
        match self {
            Language::En => "Product Revision",
            Language::ZhCn => "产品版本",
            Language::ZhTw => "產品版本",
            Language::Ru => "Ревизия продукта",
            Language::Es => "Revisión del producto",
            Language::Ja => "製品リビジョン",
            Language::Ko => "제품 리비전",
        }
    }

    pub const fn reported_capacity_scsi(self) -> &'static str {
        match self {
            Language::En => "Reported Capacity (SCSI)",
            Language::ZhCn => "报告容量 (SCSI)",
            Language::ZhTw => "報告容量 (SCSI)",
            Language::Ru => "Заявленная ёмкость (SCSI)",
            Language::Es => "Capacidad reportada (SCSI)",
            Language::Ja => "報告容量 (SCSI)",
            Language::Ko => "보고된 용량 (SCSI)",
        }
    }

    pub const fn controller_vendor(self) -> &'static str {
        match self {
            Language::En => "Controller Vendor",
            Language::ZhCn => "主控厂商",
            Language::ZhTw => "主控廠商",
            Language::Ru => "Производитель контроллера",
            Language::Es => "Fabricante del controlador",
            Language::Ja => "コントローラーベンダー",
            Language::Ko => "컨트롤러 제조업체",
        }
    }

    pub const fn controller_part_number(self) -> &'static str {
        match self {
            Language::En => "Controller Part-Number",
            Language::ZhCn => "主控型号",
            Language::ZhTw => "主控型號",
            Language::Ru => "Модель контроллера",
            Language::Es => "Número de parte del controlador",
            Language::Ja => "コントローラー型番",
            Language::Ko => "컨트롤러 파트 번호",
        }
    }

    pub const fn firmware(self) -> &'static str {
        match self {
            Language::En => "Firmware",
            Language::ZhCn => "固件版本",
            Language::ZhTw => "韌體版本",
            Language::Ru => "Прошивка",
            Language::Es => "Firmware",
            Language::Ja => "ファームウェア",
            Language::Ko => "펌웨어",
        }
    }

    pub const fn flash_part_number(self) -> &'static str {
        match self {
            Language::En => "Flash Part Number",
            Language::ZhCn => "闪存型号",
            Language::ZhTw => "快閃記憶體型號",
            Language::Ru => "Модель флеш-памяти",
            Language::Es => "Número de parte Flash",
            Language::Ja => "フラッシュ型番",
            Language::Ko => "플래시 파트 번호",
        }
    }

    pub const fn flash_id(self) -> &'static str {
        match self {
            Language::En => "Flash ID",
            Language::ZhCn => "闪存 ID",
            Language::ZhTw => "快閃記憶體 ID",
            Language::Ru => "ID флеш-памяти",
            Language::Es => "ID de Flash",
            Language::Ja => "フラッシュ ID",
            Language::Ko => "플래시 ID",
        }
    }

    pub const fn flash_configuration(self) -> &'static str {
        match self {
            Language::En => "Flash Configuration",
            Language::ZhCn => "闪存配置",
            Language::ZhTw => "快閃記憶體組態",
            Language::Ru => "Конфигурация флеш-памяти",
            Language::Es => "Configuración Flash",
            Language::Ja => "フラッシュ構成",
            Language::Ko => "플래시 구성",
        }
    }

    pub const fn flash_capacity(self) -> &'static str {
        match self {
            Language::En => "Flash Capacity",
            Language::ZhCn => "闪存容量",
            Language::ZhTw => "快閃記憶體容量",
            Language::Ru => "Ёмкость флеш-памяти",
            Language::Es => "Capacidad Flash",
            Language::Ja => "フラッシュ容量",
            Language::Ko => "플래시 용량",
        }
    }

    pub const fn vendor_probe_error(self) -> &'static str {
        match self {
            Language::En => "Vendor Probe Error",
            Language::ZhCn => "主控探测错误",
            Language::ZhTw => "主控偵測錯誤",
            Language::Ru => "Ошибка опроса контроллера",
            Language::Es => "Error de sondeo del controlador",
            Language::Ja => "コントローラー検出エラー",
            Language::Ko => "컨트롤러 검색 오류",
        }
    }

    pub const fn scsi_error(self) -> &'static str {
        match self {
            Language::En => "SCSI Error",
            Language::ZhCn => "SCSI 错误",
            Language::ZhTw => "SCSI 錯誤",
            Language::Ru => "Ошибка SCSI",
            Language::Es => "Error SCSI",
            Language::Ja => "SCSI エラー",
            Language::Ko => "SCSI 오류",
        }
    }

    pub const fn notice(self) -> &'static str {
        match self {
            Language::En => "Note",
            Language::ZhCn => "提示",
            Language::ZhTw => "提示",
            Language::Ru => "Примечание",
            Language::Es => "Nota",
            Language::Ja => "注意",
            Language::Ko => "참고",
        }
    }

    pub const fn firstchip_u3_replug_note(self) -> &'static str {
        match self {
            Language::En => "FirstChip USB 3.0 (FC3379/ZC3281) controllers may enter an unresponsive mode after vendor probing; unplug and replug the drive to use it normally.",
            Language::ZhCn => "一芯 USB 3.0（FC3379/ZC3281）主控在探测后可能进入无响应状态；如需继续正常使用，请拔出并重新插入 U 盘。",
            Language::ZhTw => "一芯 USB 3.0（FC3379/ZC3281）主控在偵測後可能進入無回應狀態；如需繼續正常使用，請拔出並重新插入隨身碟。",
            Language::Ru => "Контроллеры FirstChip USB 3.0 (FC3379/ZC3281) могут перестать отвечать после опроса; отключите и снова подключите накопитель для обычной работы.",
            Language::Es => "Los controladores FirstChip USB 3.0 (FC3379/ZC3281) pueden dejar de responder tras el sondeo; desconecte y vuelva a conectar la unidad para usarla normalmente.",
            Language::Ja => "FirstChip USB 3.0 (FC3379/ZC3281) コントローラーは検出後に応答しなくなる場合があります。通常どおり使用する場合はドライブを抜き差ししてください。",
            Language::Ko => "FirstChip USB 3.0 (FC3379/ZC3281) 컨트롤러는 검색 후 응답하지 않을 수 있습니다. 정상적으로 사용하려면 드라이브를 분리했다가 다시 연결하세요.",
        }
    }

    pub const fn db_missing_title(self) -> &'static str {
        match self {
            Language::En => "ChipGenius Database Required",
            Language::ZhCn => "需要导入 ChipGenius 数据库",
            Language::ZhTw => "需要匯入 ChipGenius 資料庫",
            Language::Ru => "Требуется база данных ChipGenius",
            Language::Es => "Se requiere la base de datos de ChipGenius",
            Language::Ja => "ChipGenius データベースが必要です",
            Language::Ko => "ChipGenius 데이터베이스 필요",
        }
    }

    pub const fn db_missing_body(self) -> &'static str {
        match self {
            Language::En => "No valid converted ChipGenius database (chips.toml) was found. Drag and drop Chips.wdb here or select the file to convert it locally to UTF-8 TOML. ChipGenie does not distribute ChipGenius's database.",
            Language::ZhCn => "未找到有效的已转换 ChipGenius 数据库（chips.toml）。请将 Chips.wdb 拖放到此处，或选择文件在本地转换为 UTF-8 TOML。ChipGenie 不分发 ChipGenius 数据库。",
            Language::ZhTw => "找不到有效的已轉換 ChipGenius 資料庫（chips.toml）。請將 Chips.wdb 拖放到此處，或選擇檔案在本地轉換為 UTF-8 TOML。ChipGenie 不散佈 ChipGenius 資料庫。",
            Language::Ru => "Действующая конвертированная база данных ChipGenius (chips.toml) не найдена. Перетащите Chips.wdb сюда или выберите файл для локальной конвертации в UTF-8 TOML. ChipGenie не распространяет базу данных ChipGenius.",
            Language::Es => "No se encontró una base de datos de ChipGenius convertida válida (chips.toml). Arrastre y suelte Chips.wdb aquí o seleccione el archivo para convertirlo localmente a UTF-8 TOML. ChipGenie no distribuye la base de datos de ChipGenius.",
            Language::Ja => "有効な変換済み ChipGenius データベース（chips.toml）が見つかりません。Chips.wdb をここにドラッグ＆ドロップするか、ファイルを選択してローカルで UTF-8 TOML に変換してください。ChipGenie は ChipGenius のデータベースを配布しません。",
            Language::Ko => "유효한 변환된 ChipGenius 데이터베이스(chips.toml)를 찾을 수 없습니다. Chips.wdb를 여기에 끌어다 놓거나 파일을 선택하여 로컬에서 UTF-8 TOML로 변환하세요. ChipGenie는 ChipGenius 데이터베이스를 배포하지 않습니다.",
        }
    }

    pub const fn db_drop_hint(self) -> &'static str {
        match self {
            Language::En => "Drop Chips.wdb here",
            Language::ZhCn => "将 Chips.wdb 拖放到此处",
            Language::ZhTw => "將 Chips.wdb 拖放到此處",
            Language::Ru => "Перетащите Chips.wdb сюда",
            Language::Es => "Suelte Chips.wdb aquí",
            Language::Ja => "Chips.wdb をここにドロップ",
            Language::Ko => "Chips.wdb를 여기에 놓으세요",
        }
    }

    pub const fn select_wdb(self) -> &'static str {
        match self {
            Language::En => "Select Chips.wdb...",
            Language::ZhCn => "选择 Chips.wdb...",
            Language::ZhTw => "選擇 Chips.wdb...",
            Language::Ru => "Выбрать Chips.wdb...",
            Language::Es => "Seleccionar Chips.wdb...",
            Language::Ja => "Chips.wdb を選択...",
            Language::Ko => "Chips.wdb 선택...",
        }
    }

    pub const fn converting_wdb(self) -> &'static str {
        match self {
            Language::En => "Converting Chips.wdb...",
            Language::ZhCn => "正在转换 Chips.wdb...",
            Language::ZhTw => "正在轉換 Chips.wdb...",
            Language::Ru => "Конвертация Chips.wdb...",
            Language::Es => "Convirtiendo Chips.wdb...",
            Language::Ja => "Chips.wdb を変換中...",
            Language::Ko => "Chips.wdb 변환 중...",
        }
    }

    pub const fn chipgenie_db_error_title(self) -> &'static str {
        match self {
            Language::En => "ChipGenie Database Missing or Invalid",
            Language::ZhCn => "ChipGenie 数据库缺失或无效",
            Language::ZhTw => "ChipGenie 資料庫遺失或無效",
            Language::Ru => "База данных ChipGenie отсутствует или повреждена",
            Language::Es => "Base de datos de ChipGenius ausente o no válida",
            Language::Ja => "ChipGenie データベースが見つからないか無効です",
            Language::Ko => "ChipGenie 데이터베이스가 없거나 유효하지 않음",
        }
    }

    pub fn chipgenie_db_reinstall_body(self, dir_hint: &str) -> String {
        match self {
            Language::En => format!(
                "ChipGenie's own database (chipgenie.toml) is missing or invalid. Please reinstall ChipGenie or extract chipgenie.toml from the distribution archive into:\n{dir_hint}"
            ),
            Language::ZhCn => format!(
                "ChipGenie 自带数据库（chipgenie.toml）缺失或无效。请重新安装 ChipGenie，或从发行包中提取 chipgenie.toml 并放置到以下目录：\n{dir_hint}"
            ),
            Language::ZhTw => format!(
                "ChipGenie 內建資料庫（chipgenie.toml）遺失或無效。請重新安裝 ChipGenie，或從發行套件中擷取 chipgenie.toml 並放置到以下目錄：\n{dir_hint}"
            ),
            Language::Ru => format!(
                "Собственная база данных ChipGenie (chipgenie.toml) отсутствует или повреждена. Переустановите ChipGenie или извлеките chipgenie.toml из архива дистрибутива в:\n{dir_hint}"
            ),
            Language::Es => format!(
                "La base de datos propia de ChipGenie (chipgenie.toml) falta o no es válida. Reinstale ChipGenie o extraiga chipgenie.toml del paquete de distribución en:\n{dir_hint}"
            ),
            Language::Ja => format!(
                "ChipGenie 固有のデータベース（chipgenie.toml）が見つからないか無効です。ChipGenie を再インストールするか、配布アーカイブから chipgenie.toml を以下のディレクトリに展開してください：\n{dir_hint}"
            ),
            Language::Ko => format!(
                "ChipGenie 자체 데이터베이스(chipgenie.toml)가 없거나 유효하지 않습니다. ChipGenie를 다시 설치하거나 배포 아카이브에서 chipgenie.toml을 다음 디렉터리에 추출하세요:\n{dir_hint}"
            ),
        }
    }

    pub const fn retry(self) -> &'static str {
        match self {
            Language::En => "Retry",
            Language::ZhCn => "重试",
            Language::ZhTw => "重試",
            Language::Ru => "Повторить",
            Language::Es => "Reintentar",
            Language::Ja => "再試行",
            Language::Ko => "다시 시도",
        }
    }

    pub const fn quit(self) -> &'static str {
        match self {
            Language::En => "Quit",
            Language::ZhCn => "退出",
            Language::ZhTw => "結束",
            Language::Ru => "Выход",
            Language::Es => "Salir",
            Language::Ja => "終了",
            Language::Ko => "종료",
        }
    }

    pub const fn chipgenie_db_missing(self) -> &'static str {
        match self {
            Language::En => "ChipGenie database (chipgenie.toml) was not found. Reinstall ChipGenie or extract it from the distribution.",
            Language::ZhCn => "未找到 ChipGenie 数据库（chipgenie.toml）。请重新安装 ChipGenie 或从发行包中提取。",
            Language::ZhTw => "找不到 ChipGenie 資料庫（chipgenie.toml）。請重新安裝 ChipGenie 或從發行套件中擷取。",
            Language::Ru => "База данных ChipGenie (chipgenie.toml) не найдена. Переустановите ChipGenie или извлеките её из дистрибутива.",
            Language::Es => "No se encontró la base de datos de ChipGenie (chipgenie.toml). Reinstale ChipGenie o extráigala de la distribución.",
            Language::Ja => "ChipGenie データベース（chipgenie.toml）が見つかりません。ChipGenie を再インストールするか配布パッケージから展開してください。",
            Language::Ko => "ChipGenie 데이터베이스(chipgenie.toml)를 찾을 수 없습니다. ChipGenie를 다시 설치하거나 배포본에서 추출하세요.",
        }
    }

    pub fn chipgenie_db_invalid(self, err: &str) -> String {
        match self {
            Language::En => format!("ChipGenie database (chipgenie.toml) is invalid: {err}. Reinstall ChipGenie or extract it from the distribution."),
            Language::ZhCn => format!("ChipGenie 数据库（chipgenie.toml）无效：{err}。请重新安装 ChipGenie 或从发行包中提取。"),
            Language::ZhTw => format!("ChipGenie 資料庫（chipgenie.toml）無效：{err}。請重新安裝 ChipGenie 或從發行套件中擷取。"),
            Language::Ru => format!("База данных ChipGenie (chipgenie.toml) повреждена: {err}. Переустановите ChipGenie или извлеките её из дистрибутива."),
            Language::Es => format!("La base de datos de ChipGenie (chipgenie.toml) no es válida: {err}. Reinstale ChipGenie o extráigala de la distribución."),
            Language::Ja => format!("ChipGenie データベース（chipgenie.toml）が無効です：{err}。ChipGenie を再インストールするか配布パッケージから展開してください。"),
            Language::Ko => format!("ChipGenie 데이터베이스(chipgenie.toml)가 유효하지 않습니다: {err}. ChipGenie를 다시 설치하거나 배포본에서 추출하세요."),
        }
    }

    pub fn wdb_convert_failed(self, err: &str) -> String {
        match self {
            Language::En => format!("Failed to convert Chips.wdb: {err}"),
            Language::ZhCn => format!("转换 Chips.wdb 失败：{err}"),
            Language::ZhTw => format!("轉換 Chips.wdb 失敗：{err}"),
            Language::Ru => format!("Не удалось конвертировать Chips.wdb: {err}"),
            Language::Es => format!("No se pudo convertir Chips.wdb: {err}"),
            Language::Ja => format!("Chips.wdb の変換に失敗しました：{err}"),
            Language::Ko => format!("Chips.wdb 변환 실패: {err}"),
        }
    }

    pub fn chips_db_converted(self, date: &str, usb: usize, flash: usize) -> String {
        match self {
            Language::En => {
                format!("Converted Chips.wdb ({date}): {usb} USB entries, {flash} flash entries.")
            }
            Language::ZhCn => {
                format!("已转换 Chips.wdb（{date}）：{usb} 条 USB 记录，{flash} 条闪存记录。")
            }
            Language::ZhTw => {
                format!("已轉換 Chips.wdb（{date}）：{usb} 筆 USB 記錄，{flash} 筆快閃記憶體記錄。")
            }
            Language::Ru => {
                format!("Chips.wdb конвертирована ({date}): {usb} записей USB, {flash} записей флеш-памяти.")
            }
            Language::Es => {
                format!("Chips.wdb convertida ({date}): {usb} entradas USB, {flash} entradas flash.")
            }
            Language::Ja => {
                format!("Chips.wdb を変換しました（{date}）：USB {usb} 件、フラッシュ {flash} 件。")
            }
            Language::Ko => {
                format!("Chips.wdb 변환 완료 ({date}): USB {usb}개, 플래시 {flash}개 항목.")
            }
        }
    }

    pub const fn unknown(self) -> &'static str {
        match self {
            Language::En => "Unknown",
            Language::ZhCn => "未知",
            Language::ZhTw => "未知",
            Language::Ru => "Неизвестно",
            Language::Es => "Desconocido",
            Language::Ja => "不明",
            Language::Ko => "알 수 없음",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_locales_with_english_fallback() {
        assert_eq!(Language::from_locale("zh_CN.UTF-8"), Language::ZhCn);
        assert_eq!(Language::from_locale("zh-CN"), Language::ZhCn);
        assert_eq!(Language::from_locale("zh-Hans-CN"), Language::ZhCn);
        assert_eq!(Language::from_locale("zh"), Language::ZhCn);
        assert_eq!(Language::from_locale("zh_SG"), Language::ZhCn);
        assert_eq!(Language::from_locale("zh_TW.UTF-8"), Language::ZhTw);
        assert_eq!(Language::from_locale("zh-Hant-TW"), Language::ZhTw);
        assert_eq!(Language::from_locale("zh_HK.UTF-8"), Language::ZhTw);
        assert_eq!(Language::from_locale("zh-MO"), Language::ZhTw);
        assert_eq!(Language::from_locale("ru_RU.UTF-8"), Language::Ru);
        assert_eq!(Language::from_locale("ru"), Language::Ru);
        assert_eq!(Language::from_locale("es_ES.UTF-8"), Language::Es);
        assert_eq!(Language::from_locale("es-MX"), Language::Es);
        assert_eq!(Language::from_locale("es"), Language::Es);
        assert_eq!(Language::from_locale("ja_JP.UTF-8"), Language::Ja);
        assert_eq!(Language::from_locale("ja"), Language::Ja);
        assert_eq!(Language::from_locale("ko_KR.UTF-8"), Language::Ko);
        assert_eq!(Language::from_locale("ko"), Language::Ko);
        assert_eq!(Language::from_locale("en_US.UTF-8"), Language::En);
        assert_eq!(Language::from_locale("fr_FR"), Language::En);
        assert_eq!(Language::from_locale(""), Language::En);
    }

    #[test]
    fn ordered_for_system_places_system_language_first_without_duplicates() {
        for &sys in Language::ALL {
            let ordered = Language::ordered_for_system(sys);
            assert_eq!(ordered.len(), Language::ALL.len());
            assert_eq!(ordered[0], sys);
            assert_eq!(ordered.iter().filter(|&&l| l == sys).count(), 1);
        }
    }

    #[test]
    fn roundtrips_saved_language_codes() {
        for lang in Language::ALL {
            assert_eq!(Language::from_code(lang.code()), Some(*lang));
        }
        assert_eq!(Language::from_code("zh-hant"), Some(Language::ZhTw));
        assert_eq!(Language::from_code("invalid"), None);
    }

    #[test]
    fn chipgenie_db_error_messages_mention_reinstall_and_dir() {
        for lang in Language::ALL {
            let body = lang.chipgenie_db_reinstall_body("/opt/chipgenie");
            assert!(body.contains("chipgenie.toml"));
            assert!(body.contains("/opt/chipgenie"));
            assert!(!lang.retry().is_empty());
            assert!(!lang.quit().is_empty());
            assert!(!lang.display_name().is_empty());
            assert!(!lang.chips_db_converted("2020-01-01", 10, 20).is_empty());
        }
    }
}
