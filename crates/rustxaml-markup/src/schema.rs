//! Все встроенные типы, свойства и события. Один список на разметку, движок и подсказки в IDE.

/// Номер свойства. Свои свойства (`x:Members`) продолжают нумерацию встроенных.
pub type Prop = u16;

/// Какие значения принимает свойство.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bool,
    Number,
    /// Число или `Auto`.
    Length,
    Text,
    /// Цвет или кисть.
    Brush,
    /// `1`, `1,2` или `1,2,3,4`.
    Thickness,
    CornerRadius,
    /// `Auto,*,2*,120`.
    GridLengths,
    /// `x,y`.
    Point,
    /// Тень: `сдвиг-x сдвиг-y размытие цвет`.
    Shadow,
    Transform,
    /// Контур в языке `Path.Data`.
    Geometry,
    /// Путь к картинке.
    Image,
    FontWeight,
    Enum(&'static [&'static str]),
    Style,
    ControlTemplate,
    DataTemplate,
    Transitions,
    /// Команда модели, задаётся привязкой.
    Command,
    /// Путь к данным модели, задаётся привязкой.
    Items,
    /// Текст, элемент или данные.
    Object,
    /// Вложенные элементы.
    Children,
    Resources,
}

pub struct PropDef {
    pub name: &'static str,
    /// `true` — задаётся другим элементам: `Grid.Row`.
    pub attached: bool,
    pub kind: Kind,
    /// В том же виде, что в разметке.
    pub default: &'static str,
    /// `L` меняет размеры, `R` — только вид, `I` наследуется вложенными.
    pub flags: &'static str,
    pub owners: &'static [T],
    pub doc: &'static str,
}

impl PropDef {
    pub fn affects_layout(&self) -> bool {
        self.flags.contains('L')
    }

    pub fn inherits(&self) -> bool {
        self.flags.contains('I')
    }
}

pub struct TypeDef {
    pub name: &'static str,
    pub base: Option<T>,
    /// Свойство для содержимого между тегами.
    pub content: Option<Prop>,
    /// Можно ли написать тегом.
    pub creatable: bool,
    pub doc: &'static str,
}

pub struct EventDef {
    pub name: &'static str,
    /// Имя из WPF или Avalonia, которое тоже принимается.
    pub alias: &'static str,
    pub owners: &'static [T],
    pub doc: &'static str,
}

macro_rules! types {
    ($($name:ident: $base:expr, $content:expr, $creatable:expr, $doc:expr;)*) => {
        /// Встроенный тип.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[repr(u8)]
        pub enum T { $($name),* }

        pub static TYPES: &[TypeDef] = &[$(TypeDef {
            name: stringify!($name), base: $base, content: $content, creatable: $creatable, doc: $doc,
        }),*];

        impl T {
            pub const ALL: &[T] = &[$(T::$name),*];
        }
    };
}

macro_rules! props {
    ($($id:ident $name:literal $attached:literal: $kind:expr, $default:literal, $flags:literal, [$($owner:ident)*], $doc:literal;)*) => {
        #[allow(non_camel_case_types, clippy::enum_variant_names)]
        #[repr(u16)]
        enum Ids { $($id),*, Count }

        /// Номера встроенных свойств.
        #[allow(non_upper_case_globals)]
        pub mod p {
            use super::{Ids, Prop};
            $(pub const $id: Prop = Ids::$id as Prop;)*
            /// Отсюда нумеруются свои свойства.
            pub const FIRST_CUSTOM: Prop = Ids::Count as Prop;
        }

        pub static PROPS: &[PropDef] = &[$(PropDef {
            name: $name, attached: $attached, kind: $kind, default: $default, flags: $flags,
            owners: &[$(T::$owner),*], doc: $doc,
        }),*];
    };
}

macro_rules! events {
    ($($id:ident $alias:literal [$($owner:ident)*] $doc:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum Event { $($id),* }

        pub static EVENTS: &[EventDef] = &[$(EventDef {
            name: stringify!($id), alias: $alias, owners: &[$(T::$owner),*], doc: $doc,
        }),*];

        impl Event {
            pub const ALL: &[Event] = &[$(Event::$id),*];
        }
    };
}

types! {
    FrameworkElement: None, None, false, "Общий предок всех элементов.";
    Panel: Some(T::FrameworkElement), Some(p::Children), false, "Общий предок панелей.";
    Grid: Some(T::Panel), Some(p::Children), true, "Таблица из строк и столбцов.";
    StackPanel: Some(T::Panel), Some(p::Children), true, "Элементы друг за другом.";
    DockPanel: Some(T::Panel), Some(p::Children), true, "Элементы прижаты к краям, последний занимает остаток.";
    WrapPanel: Some(T::Panel), Some(p::Children), true, "Элементы в строку с переносом.";
    Canvas: Some(T::Panel), Some(p::Children), true, "Элементы по координатам.";
    Border: Some(T::FrameworkElement), Some(p::Child), true, "Рамка, фон и скругление вокруг одного элемента.";
    TextBlock: Some(T::FrameworkElement), Some(p::Text), true, "Текст.";
    Image: Some(T::FrameworkElement), None, true, "Картинка PNG или JPEG.";
    Shape: Some(T::FrameworkElement), None, false, "Общий предок фигур.";
    Rectangle: Some(T::Shape), None, true, "Прямоугольник.";
    Ellipse: Some(T::Shape), None, true, "Эллипс.";
    Path: Some(T::Shape), None, true, "Контур, например значок.";
    ContentPresenter: Some(T::FrameworkElement), Some(p::Content), true, "Место для Content внутри шаблона.";
    ItemsPresenter: Some(T::FrameworkElement), None, true, "Место для строк списка внутри шаблона.";
    TextPresenter: Some(T::FrameworkElement), None, true, "Место для вводимого текста внутри шаблона TextBox.";
    Track: Some(T::Panel), Some(p::Children), true, "Дорожка внутри шаблона Slider и ProgressBar: первый элемент — заполненная часть, второй — бегунок.";
    Popup: Some(T::FrameworkElement), Some(p::Child), true, "Содержимое поверх окна.";
    Control: Some(T::FrameworkElement), None, false, "Общий предок контролов: внешний вид задаёт Template.";
    ContentControl: Some(T::Control), Some(p::Content), true, "Контрол с содержимым.";
    UserControl: Some(T::ContentControl), Some(p::Content), true, "Свой контрол из пары .xaml и .rs.";
    Window: Some(T::ContentControl), Some(p::Content), true, "Окно.";
    ScrollViewer: Some(T::ContentControl), Some(p::Content), true, "Прокручиваемая область.";
    ToolTip: Some(T::ContentControl), Some(p::Content), true, "Подсказка при наведении.";
    ButtonBase: Some(T::ContentControl), Some(p::Content), false, "Общий предок кнопок.";
    Button: Some(T::ButtonBase), Some(p::Content), true, "Кнопка.";
    RepeatButton: Some(T::ButtonBase), Some(p::Content), true, "Кнопка, которая срабатывает, пока нажата.";
    HyperlinkButton: Some(T::ButtonBase), Some(p::Content), true, "Ссылка.";
    ToggleButton: Some(T::ButtonBase), Some(p::Content), true, "Кнопка с фиксацией.";
    CheckBox: Some(T::ToggleButton), Some(p::Content), true, "Галочка.";
    RadioButton: Some(T::ToggleButton), Some(p::Content), true, "Выбор одного из группы.";
    ToggleSwitch: Some(T::Control), None, true, "Переключатель.";
    RangeBase: Some(T::Control), None, false, "Общий предок Slider и ProgressBar.";
    Slider: Some(T::RangeBase), None, true, "Ползунок.";
    ProgressBar: Some(T::RangeBase), None, true, "Полоса выполнения.";
    ProgressRing: Some(T::RangeBase), None, true, "Кольцо ожидания.";
    TextBox: Some(T::Control), Some(p::Text), true, "Поле ввода.";
    PasswordBox: Some(T::Control), None, true, "Поле пароля.";
    ItemsControl: Some(T::Control), Some(p::Items), true, "Повторяет шаблон для каждого элемента данных.";
    Selector: Some(T::ItemsControl), Some(p::Items), false, "Общий предок списков с выбором.";
    ListBox: Some(T::Selector), Some(p::Items), true, "Список.";
    ComboBox: Some(T::Selector), Some(p::Items), true, "Выпадающий список.";
    ListBoxItem: Some(T::ContentControl), Some(p::Content), true, "Строка списка.";
    ComboBoxItem: Some(T::ListBoxItem), Some(p::Content), true, "Строка выпадающего списка.";
}

const ALIGN_X: Kind = Kind::Enum(&["Left", "Center", "Right", "Stretch"]);
const ALIGN_Y: Kind = Kind::Enum(&["Top", "Center", "Bottom", "Stretch"]);
const ORIENTATION: Kind = Kind::Enum(&["Vertical", "Horizontal"]);
const SCROLL: Kind = Kind::Enum(&["Auto", "Visible", "Hidden", "Disabled"]);
const PLACEMENT: Kind = Kind::Enum(&["Bottom", "Top", "Left", "Right", "Pointer"]);

props! {
    Width "Width" false: Kind::Length, "Auto", "L", [FrameworkElement], "Ширина.";
    Height "Height" false: Kind::Length, "Auto", "L", [FrameworkElement], "Высота.";
    MinWidth "MinWidth" false: Kind::Number, "0", "L", [FrameworkElement], "Наименьшая ширина.";
    MinHeight "MinHeight" false: Kind::Number, "0", "L", [FrameworkElement], "Наименьшая высота.";
    MaxWidth "MaxWidth" false: Kind::Number, "Infinity", "L", [FrameworkElement], "Наибольшая ширина.";
    MaxHeight "MaxHeight" false: Kind::Number, "Infinity", "L", [FrameworkElement], "Наибольшая высота.";
    Margin "Margin" false: Kind::Thickness, "0", "L", [FrameworkElement], "Отступ снаружи: слева,сверху,справа,снизу.";
    HorizontalAlignment "HorizontalAlignment" false: ALIGN_X, "Stretch", "L", [FrameworkElement], "Место по горизонтали.";
    VerticalAlignment "VerticalAlignment" false: ALIGN_Y, "Stretch", "L", [FrameworkElement], "Место по вертикали.";
    Visibility "Visibility" false: Kind::Enum(&["Visible", "Collapsed", "Hidden"]), "Visible", "L", [FrameworkElement], "Collapsed не занимает места, Hidden занимает.";
    Opacity "Opacity" false: Kind::Number, "1", "R", [FrameworkElement], "Непрозрачность от 0 до 1.";
    IsEnabled "IsEnabled" false: Kind::Bool, "True", "RI", [FrameworkElement], "Доступен ли элемент.";
    IsHitTestVisible "IsHitTestVisible" false: Kind::Bool, "True", "", [FrameworkElement], "Замечает ли элемент мышь.";
    ToolTip "ToolTip" false: Kind::Object, "", "", [FrameworkElement], "Подсказка при наведении.";
    Tag "Tag" false: Kind::Object, "", "", [FrameworkElement], "Любое своё значение.";
    DataContext "DataContext" false: Kind::Object, "", "", [FrameworkElement], "Часть модели, к которой привязаны вложенные элементы.";
    Style "Style" false: Kind::Style, "", "L", [FrameworkElement], "Стиль.";
    Resources "Resources" false: Kind::Resources, "", "L", [FrameworkElement], "Ресурсы, видимые внутри элемента.";
    RenderTransform "RenderTransform" false: Kind::Transform, "", "R", [FrameworkElement], "Сдвиг, масштаб, поворот: translate(4,0) rotate(15).";
    RenderTransformOrigin "RenderTransformOrigin" false: Kind::Point, "0.5,0.5", "R", [FrameworkElement], "Неподвижная точка преобразования в долях размера.";
    Transitions "Transitions" false: Kind::Transitions, "", "", [FrameworkElement], "Плавные изменения свойств.";
    Cursor "Cursor" false: Kind::Enum(&["Arrow", "Hand", "IBeam", "SizeWE", "SizeNS", "SizeAll", "Cross", "No", "Wait"]), "Arrow", "", [FrameworkElement], "Вид указателя мыши.";
    ClipToBounds "ClipToBounds" false: Kind::Bool, "False", "R", [FrameworkElement], "Обрезать содержимое по границам.";
    Foreground "Foreground" false: Kind::Brush, "Black", "RI", [FrameworkElement], "Цвет текста, наследуется.";
    FontSize "FontSize" false: Kind::Number, "14", "LI", [FrameworkElement], "Размер шрифта, наследуется.";
    FontFamily "FontFamily" false: Kind::Text, "", "LI", [FrameworkElement], "Шрифт, наследуется. Через запятую — запасные.";
    FontWeight "FontWeight" false: Kind::FontWeight, "Normal", "LI", [FrameworkElement], "Жирность, наследуется.";
    FontStyle "FontStyle" false: Kind::Enum(&["Normal", "Italic"]), "Normal", "LI", [FrameworkElement], "Курсив, наследуется.";
    IsPointerOver "IsPointerOver" false: Kind::Bool, "False", "R", [FrameworkElement], "Мышь над элементом. Для триггеров.";
    IsPressed "IsPressed" false: Kind::Bool, "False", "R", [FrameworkElement], "Элемент нажат. Для триггеров.";
    IsFocused "IsFocused" false: Kind::Bool, "False", "R", [FrameworkElement], "Элемент в фокусе. Для триггеров.";
    IsKeyboardFocused "IsKeyboardFocused" false: Kind::Bool, "False", "R", [FrameworkElement], "Фокус пришёл с клавиатуры. Для триггеров.";

    GridRow "Row" true: Kind::Number, "0", "L", [Grid], "Строка, с нуля.";
    GridColumn "Column" true: Kind::Number, "0", "L", [Grid], "Столбец, с нуля.";
    GridRowSpan "RowSpan" true: Kind::Number, "1", "L", [Grid], "Сколько строк занять.";
    GridColumnSpan "ColumnSpan" true: Kind::Number, "1", "L", [Grid], "Сколько столбцов занять.";
    CanvasLeft "Left" true: Kind::Length, "Auto", "L", [Canvas], "Расстояние от левого края.";
    CanvasTop "Top" true: Kind::Length, "Auto", "L", [Canvas], "Расстояние от верхнего края.";
    CanvasRight "Right" true: Kind::Length, "Auto", "L", [Canvas], "Расстояние от правого края.";
    CanvasBottom "Bottom" true: Kind::Length, "Auto", "L", [Canvas], "Расстояние от нижнего края.";
    DockPanelDock "Dock" true: Kind::Enum(&["Left", "Top", "Right", "Bottom"]), "Left", "L", [DockPanel], "К какому краю прижать.";
    PanelZIndex "ZIndex" true: Kind::Number, "0", "R", [Panel], "Больше — выше соседей.";

    Children "Children" false: Kind::Children, "", "L", [Panel], "Вложенные элементы.";
    Child "Child" false: Kind::Object, "", "L", [Border Popup], "Вложенный элемент.";
    Background "Background" false: Kind::Brush, "", "R", [Panel Border Control ContentPresenter TextPresenter], "Фон.";
    BorderBrush "BorderBrush" false: Kind::Brush, "", "R", [Panel Border Control ContentPresenter], "Цвет рамки.";
    BorderThickness "BorderThickness" false: Kind::Thickness, "0", "L", [Panel Border Control ContentPresenter], "Толщина рамки.";
    CornerRadius "CornerRadius" false: Kind::CornerRadius, "0", "R", [Panel Border Control ContentPresenter Image], "Скругление углов.";
    Padding "Padding" false: Kind::Thickness, "0", "L", [Panel Border Control ContentPresenter TextBlock], "Отступ внутри.";
    BoxShadow "BoxShadow" false: Kind::Shadow, "", "R", [Panel Border], "Тень: сдвиг-x сдвиг-y размытие цвет.";
    Orientation "Orientation" false: ORIENTATION, "Vertical", "L", [StackPanel WrapPanel Slider Track], "Направление.";
    Spacing "Spacing" false: Kind::Number, "0", "L", [StackPanel WrapPanel], "Промежуток между элементами.";
    RowDefinitions "RowDefinitions" false: Kind::GridLengths, "", "L", [Grid], "Строки: Auto,*,2*,40.";
    ColumnDefinitions "ColumnDefinitions" false: Kind::GridLengths, "", "L", [Grid], "Столбцы: Auto,*,2*,40.";
    RowSpacing "RowSpacing" false: Kind::Number, "0", "L", [Grid], "Промежуток между строками.";
    ColumnSpacing "ColumnSpacing" false: Kind::Number, "0", "L", [Grid], "Промежуток между столбцами.";
    LastChildFill "LastChildFill" false: Kind::Bool, "True", "L", [DockPanel], "Последний элемент занимает остаток.";
    ItemWidth "ItemWidth" false: Kind::Length, "Auto", "L", [WrapPanel], "Одинаковая ширина элементов.";
    ItemHeight "ItemHeight" false: Kind::Length, "Auto", "L", [WrapPanel], "Одинаковая высота элементов.";

    Text "Text" false: Kind::Text, "", "L", [TextBlock TextBox], "Текст.";
    TextWrapping "TextWrapping" false: Kind::Enum(&["NoWrap", "Wrap"]), "NoWrap", "L", [TextBlock TextBox], "Перенос по словам.";
    TextTrimming "TextTrimming" false: Kind::Enum(&["None", "CharacterEllipsis"]), "None", "L", [TextBlock], "Многоточие вместо того, что не поместилось.";
    TextAlignment "TextAlignment" false: Kind::Enum(&["Left", "Center", "Right"]), "Left", "R", [TextBlock TextBox], "Выравнивание строк.";
    LineHeight "LineHeight" false: Kind::Length, "Auto", "L", [TextBlock], "Высота строки.";
    TextDecorations "TextDecorations" false: Kind::Enum(&["None", "Underline", "Strikethrough"]), "None", "R", [TextBlock], "Подчёркивание или зачёркивание.";

    Source "Source" false: Kind::Image, "", "L", [Image], "Файл картинки, путь от этого .xaml.";
    Stretch "Stretch" false: Kind::Enum(&["None", "Fill", "Uniform", "UniformToFill"]), "Uniform", "L", [Image Path], "Как занять место.";
    Fill "Fill" false: Kind::Brush, "", "R", [Shape], "Заливка.";
    Stroke "Stroke" false: Kind::Brush, "", "R", [Shape], "Цвет обводки.";
    StrokeThickness "StrokeThickness" false: Kind::Number, "1", "R", [Shape], "Толщина обводки.";
    RadiusX "RadiusX" false: Kind::Number, "0", "R", [Rectangle], "Скругление углов.";
    RadiusY "RadiusY" false: Kind::Number, "0", "R", [Rectangle], "Скругление углов.";
    Data "Data" false: Kind::Geometry, "", "L", [Path], "Контур: M0,0 L10,10.";

    Content "Content" false: Kind::Object, "", "L", [ContentControl ContentPresenter], "Содержимое: текст, элемент или данные.";
    ContentTemplate "ContentTemplate" false: Kind::DataTemplate, "", "L", [ContentControl ContentPresenter], "Как показать данные из Content.";
    HorizontalContentAlignment "HorizontalContentAlignment" false: ALIGN_X, "Center", "L", [Control ContentPresenter], "Место содержимого по горизонтали.";
    VerticalContentAlignment "VerticalContentAlignment" false: ALIGN_Y, "Center", "L", [Control ContentPresenter], "Место содержимого по вертикали.";
    Template "Template" false: Kind::ControlTemplate, "", "L", [Control], "Из чего состоит контрол.";
    IsTabStop "IsTabStop" false: Kind::Bool, "True", "", [Control], "Получает ли фокус.";
    TabIndex "TabIndex" false: Kind::Number, "2147483647", "", [Control], "Порядок перехода по Tab.";
    Header "Header" false: Kind::Object, "", "L", [Slider TextBox PasswordBox ComboBox ToggleSwitch], "Подпись над контролом.";
    PlaceholderText "PlaceholderText" false: Kind::Text, "", "L", [TextBox PasswordBox ComboBox], "Подсказка в пустом поле.";

    Command "Command" false: Kind::Command, "", "", [ButtonBase], "Команда модели: {Binding Save}.";
    CommandParameter "CommandParameter" false: Kind::Object, "", "", [ButtonBase], "Значение для команды.";
    NavigateUri "NavigateUri" false: Kind::Text, "", "", [HyperlinkButton], "Адрес, который откроется в браузере.";
    IsChecked "IsChecked" false: Kind::Bool, "False", "R", [ToggleButton], "Включено ли.";
    GroupName "GroupName" false: Kind::Text, "", "", [RadioButton], "Группа; без неё — соседи по панели.";
    IsOn "IsOn" false: Kind::Bool, "False", "R", [ToggleSwitch], "Включён ли переключатель.";
    OnContent "OnContent" false: Kind::Object, "Вкл.", "L", [ToggleSwitch], "Подпись во включённом состоянии.";
    OffContent "OffContent" false: Kind::Object, "Откл.", "L", [ToggleSwitch], "Подпись в выключенном состоянии.";

    Minimum "Minimum" false: Kind::Number, "0", "L", [RangeBase], "Наименьшее значение.";
    Maximum "Maximum" false: Kind::Number, "100", "L", [RangeBase], "Наибольшее значение.";
    Value "Value" false: Kind::Number, "0", "L", [RangeBase], "Значение.";
    SmallChange "SmallChange" false: Kind::Number, "1", "", [Slider], "Шаг стрелками.";
    LargeChange "LargeChange" false: Kind::Number, "10", "", [Slider], "Шаг клавишами PageUp и PageDown.";
    StepFrequency "StepFrequency" false: Kind::Number, "1", "", [Slider], "Шаг значений; 0 — плавно.";
    IsIndeterminate "IsIndeterminate" false: Kind::Bool, "False", "R", [ProgressBar ProgressRing], "Время выполнения неизвестно.";
    IsActive "IsActive" false: Kind::Bool, "True", "R", [ProgressRing], "Показывать ли кольцо.";

    IsReadOnly "IsReadOnly" false: Kind::Bool, "False", "", [TextBox], "Только чтение.";
    AcceptsReturn "AcceptsReturn" false: Kind::Bool, "False", "", [TextBox], "Несколько строк.";
    MaxLength "MaxLength" false: Kind::Number, "0", "", [TextBox PasswordBox], "Наибольшая длина; 0 — без ограничения.";
    Password "Password" false: Kind::Text, "", "R", [PasswordBox], "Введённый пароль.";
    PasswordChar "PasswordChar" false: Kind::Text, "●", "R", [PasswordBox], "Чем заменять знаки.";
    SelectionBrush "SelectionBrush" false: Kind::Brush, "#0078D4", "R", [TextBox PasswordBox TextPresenter], "Цвет выделения.";
    HasText "HasText" false: Kind::Bool, "False", "", [TextBox PasswordBox], "Введено ли что-нибудь. Для триггеров.";
    HasError "HasError" false: Kind::Bool, "False", "", [TextBox], "Введённое не подошло модели. Для триггеров.";

    Items "Items" false: Kind::Children, "", "L", [ItemsControl], "Строки, написанные в разметке.";
    ItemsSource "ItemsSource" false: Kind::Items, "", "L", [ItemsControl], "Список модели: {Binding Tasks}.";
    ItemTemplate "ItemTemplate" false: Kind::DataTemplate, "", "L", [ItemsControl], "Как показать один элемент.";
    ItemsPanel "ItemsPanel" false: Kind::ControlTemplate, "", "L", [ItemsControl], "Панель для строк. По умолчанию — столбик, в котором создаются только видимые.";
    DisplayMemberPath "DisplayMemberPath" false: Kind::Text, "", "L", [ItemsControl], "Поле, которое показать вместо шаблона.";
    SelectedIndex "SelectedIndex" false: Kind::Number, "-1", "R", [Selector], "Выбранная строка, с нуля; -1 — ничего.";
    IsSelected "IsSelected" false: Kind::Bool, "False", "R", [ListBoxItem], "Выбрана ли строка.";
    IsDropDownOpen "IsDropDownOpen" false: Kind::Bool, "False", "", [ComboBox], "Раскрыт ли список.";
    MaxDropDownHeight "MaxDropDownHeight" false: Kind::Number, "300", "L", [ComboBox], "Наибольшая высота списка.";
    SelectionBoxItem "SelectionBoxItem" false: Kind::Object, "", "L", [ComboBox], "Выбранная строка. Для шаблона.";

    HorizontalScrollBarVisibility "HorizontalScrollBarVisibility" false: SCROLL, "Disabled", "L", [ScrollViewer ListBox TextBox], "Прокрутка вбок.";
    VerticalScrollBarVisibility "VerticalScrollBarVisibility" false: SCROLL, "Auto", "L", [ScrollViewer ListBox TextBox], "Прокрутка вниз.";
    IsOpen "IsOpen" false: Kind::Bool, "False", "L", [Popup], "Показан ли.";
    Placement "Placement" false: PLACEMENT, "Bottom", "L", [Popup ToolTip], "С какой стороны от владельца.";

    Title "Title" false: Kind::Text, "", "", [Window], "Заголовок окна.";
    RequestedTheme "RequestedTheme" false: Kind::Enum(&["Default", "Light", "Dark"]), "Default", "L", [Window], "Тема; Default — как в системе.";
    SystemBackdrop "SystemBackdrop" false: Kind::Enum(&["None", "Mica"]), "None", "R", [Window], "Фон Windows 11; в других системах — обычный фон темы.";
    WindowStartupLocation "WindowStartupLocation" false: Kind::Enum(&["Manual", "CenterScreen", "CenterOwner"]), "CenterScreen", "", [Window], "Где появится окно.";
    ResizeMode "ResizeMode" false: Kind::Enum(&["CanResize", "NoResize"]), "CanResize", "", [Window], "Можно ли менять размер мышью.";
    SizeToContent "SizeToContent" false: Kind::Enum(&["Manual", "WidthAndHeight", "Width", "Height"]), "Manual", "", [Window], "Подобрать размер окна под содержимое.";
    Topmost "Topmost" false: Kind::Bool, "False", "", [Window], "Поверх других окон.";
    Icon "Icon" false: Kind::Image, "", "", [Window], "Значок окна.";
}

events! {
    Loaded "" [FrameworkElement] "Элемент показан первый раз.";
    SizeChanged "" [FrameworkElement] "Изменился размер.";
    PointerEntered "MouseEnter" [FrameworkElement] "Мышь зашла на элемент.";
    PointerExited "MouseLeave" [FrameworkElement] "Мышь ушла с элемента.";
    PointerMoved "MouseMove" [FrameworkElement] "Мышь двигается над элементом.";
    PreviewPointerPressed "PreviewMouseDown" [FrameworkElement] "Кнопка мыши нажата; сначала у внешних элементов.";
    PointerPressed "MouseDown" [FrameworkElement] "Кнопка мыши нажата.";
    PointerReleased "MouseUp" [FrameworkElement] "Кнопка мыши отпущена.";
    PointerWheelChanged "MouseWheel" [FrameworkElement] "Колесо мыши.";
    Tapped "" [FrameworkElement] "Нажатие и отпускание на элементе.";
    DoubleTapped "MouseDoubleClick" [FrameworkElement] "Двойной щелчок.";
    RightTapped "MouseRightButtonUp" [FrameworkElement] "Щелчок правой кнопкой.";
    PreviewKeyDown "" [FrameworkElement] "Нажата клавиша; сначала у внешних элементов.";
    KeyDown "" [FrameworkElement] "Нажата клавиша.";
    KeyUp "" [FrameworkElement] "Отпущена клавиша.";
    GotFocus "" [FrameworkElement] "Элемент получил фокус.";
    LostFocus "" [FrameworkElement] "Элемент потерял фокус.";
    Click "" [ButtonBase] "Кнопка нажата.";
    Checked "" [ToggleButton] "Включено.";
    Unchecked "" [ToggleButton] "Выключено.";
    Toggled "" [ToggleSwitch] "Переключатель изменился.";
    ValueChanged "" [RangeBase] "Изменилось значение.";
    TextChanged "" [TextBox] "Изменился текст.";
    PasswordChanged "" [PasswordBox] "Изменился пароль.";
    SelectionChanged "" [Selector] "Выбрана другая строка.";
    DropDownOpened "" [ComboBox] "Список раскрыт.";
    DropDownClosed "" [ComboBox] "Список закрыт.";
    Closing "" [Window] "Окно закрывается; e.cancel() оставит его открытым.";
    Closed "" [Window] "Окно закрыто.";
}

impl T {
    pub fn def(self) -> &'static TypeDef {
        &TYPES[self as usize]
    }

    pub fn name(self) -> &'static str {
        self.def().name
    }

    pub fn is(self, base: T) -> bool {
        let mut at = Some(self);
        while let Some(t) = at {
            if t == base {
                return true;
            }
            at = t.def().base;
        }
        false
    }

    pub fn find(name: &str) -> Option<T> {
        let name = match name {
            "ListView" => "ListBox",
            "ListViewItem" => "ListBoxItem",
            "ToggleSwitchButton" => "ToggleSwitch",
            _ => name,
        };
        T::ALL.iter().copied().find(|t| t.name() == name)
    }
}

/// Свойство типа по имени в разметке: `Width`, а для чужих — `Grid.Row`.
pub fn find_prop(ty: T, name: &str) -> Option<Prop> {
    if let Some((owner, name)) = name.split_once('.') {
        let owner = T::find(owner)?;
        return PROPS
            .iter()
            .position(|p| p.name == name && p.owners.iter().any(|&o| owner.is(o) || o.is(owner)))
            .map(|i| i as Prop)
            .filter(|&i| PROPS[i as usize].attached || has_prop(ty, i));
    }
    PROPS
        .iter()
        .position(|p| !p.attached && p.name == name && p.owners.iter().any(|&o| ty.is(o)))
        .map(|i| i as Prop)
}

pub fn has_prop(ty: T, prop: Prop) -> bool {
    PROPS.get(prop as usize).is_some_and(|p| p.attached || p.owners.iter().any(|&o| ty.is(o)))
}

impl Event {
    pub fn def(self) -> &'static EventDef {
        &EVENTS[self as usize]
    }

    /// События `Preview…` идут от внешнего элемента к внутреннему.
    pub fn is_preview(self) -> bool {
        self.def().name.starts_with("Preview")
    }

    pub fn find(ty: T, name: &str) -> Option<Event> {
        Event::ALL.iter().copied().find(|e| {
            let def = e.def();
            (def.name == name || (!def.alias.is_empty() && def.alias == name))
                && def.owners.iter().any(|&o| ty.is(o))
        })
    }

    /// Что создаёт двойной щелчок по элементу в просмотре.
    pub fn default_for(ty: T) -> Event {
        [
            (T::ButtonBase, Event::Click),
            (T::TextBox, Event::TextChanged),
            (T::PasswordBox, Event::PasswordChanged),
            (T::Selector, Event::SelectionChanged),
            (T::ToggleSwitch, Event::Toggled),
            (T::RangeBase, Event::ValueChanged),
            (T::Window, Event::Loaded),
        ]
        .into_iter()
        .find(|(t, _)| ty.is(*t))
        .map_or(Event::Tapped, |(_, e)| e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_follows_inheritance() {
        assert!(T::CheckBox.is(T::Control) && !T::Border.is(T::Control));
        assert_eq!(find_prop(T::Button, "Content"), Some(p::Content));
        assert_eq!(find_prop(T::Button, "Grid.Row"), Some(p::GridRow));
        assert_eq!(find_prop(T::Button, "Row"), None);
        assert_eq!(find_prop(T::Border, "Text"), None);
        assert_eq!(find_prop(T::Button, "Button.Content"), Some(p::Content));
        assert_eq!(Event::find(T::Button, "MouseDown"), Some(Event::PointerPressed));
        assert_eq!(Event::find(T::Border, "Click"), None);
        assert_eq!(PROPS.len(), p::FIRST_CUSTOM as usize);
    }
}
