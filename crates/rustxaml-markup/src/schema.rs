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
    /// Сама привязка, а не её значение: поле, которое показывает столбец таблицы.
    Binding,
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
    Inline: Some(T::FrameworkElement), None, false, "Общий предок частей текста.";
    Run: Some(T::Inline), Some(p::Text), true, "Часть текста со своим видом.";
    LineBreak: Some(T::Inline), None, true, "Перевод строки.";
    Span: Some(T::Inline), Some(p::Inlines), true, "Несколько частей текста вместе.";
    Bold: Some(T::Span), Some(p::Inlines), true, "Жирный текст.";
    Italic: Some(T::Span), Some(p::Inlines), true, "Курсив.";
    Underline: Some(T::Span), Some(p::Inlines), true, "Подчёркнутый текст.";
    Hyperlink: Some(T::Span), Some(p::Inlines), true, "Ссылка внутри текста.";
    Image: Some(T::FrameworkElement), None, true, "Картинка PNG или JPEG.";
    Shape: Some(T::FrameworkElement), None, false, "Общий предок фигур.";
    Rectangle: Some(T::Shape), None, true, "Прямоугольник.";
    Ellipse: Some(T::Shape), None, true, "Эллипс.";
    Path: Some(T::Shape), None, true, "Контур, например значок.";
    Chart: Some(T::Shape), None, true, "Живой график: новые значения приходят справа, прежние уезжают влево. Фон непрозрачный.";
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
    RichTextBox: Some(T::Control), None, true, "Поле для текста с оформлением.";
    ItemsControl: Some(T::Control), Some(p::Items), true, "Повторяет шаблон для каждого элемента данных.";
    Selector: Some(T::ItemsControl), Some(p::Items), false, "Общий предок списков с выбором.";
    ListBox: Some(T::Selector), Some(p::Items), true, "Список.";
    ComboBox: Some(T::Selector), Some(p::Items), true, "Выпадающий список.";
    ListBoxItem: Some(T::ContentControl), Some(p::Content), true, "Строка списка.";
    ComboBoxItem: Some(T::ListBoxItem), Some(p::Content), true, "Строка выпадающего списка.";
    TabControl: Some(T::Selector), Some(p::Items), true, "Вкладки: внутри пишут TabItem.";
    TabItem: Some(T::ListBoxItem), Some(p::Content), true, "Вкладка: Header — заголовок, внутри — содержимое.";
    Menu: Some(T::ItemsControl), Some(p::Items), true, "Строка меню: внутри пишут MenuItem.";
    ContextMenu: Some(T::ItemsControl), Some(p::Items), true, "Меню по правой кнопке; задаётся свойством ContextMenu.";
    MenuItem: Some(T::ItemsControl), Some(p::Items), true, "Пункт меню; вложенные MenuItem — подменю.";
    Separator: Some(T::Control), None, true, "Черта между пунктами меню.";
    TreeView: Some(T::ItemsControl), Some(p::Items), true, "Дерево: внутри пишут TreeViewItem или задают ItemsSource и HierarchicalDataTemplate.";
    TreeViewItem: Some(T::ItemsControl), Some(p::Items), true, "Ветка дерева: Header — подпись, внутри — вложенные ветки.";
    Expander: Some(T::ContentControl), Some(p::Content), true, "Раздел, который раскрывается щелчком по заголовку.";
    GroupBox: Some(T::ContentControl), Some(p::Content), true, "Рамка с подписью.";
    GridSplitter: Some(T::Control), None, true, "Граница между столбцами или строками Grid, которую тянут мышью.";
    NumberBox: Some(T::Control), None, true, "Поле для числа с кнопками больше и меньше.";
    StatusBar: Some(T::ItemsControl), Some(p::Items), true, "Строка состояния внизу окна. DockPanel.Dock=\"Right\" прижимает вправо.";
    ToolBar: Some(T::ItemsControl), Some(p::Items), true, "Панель инструментов: кнопки внутри выглядят плоскими.";
    UniformGrid: Some(T::Panel), Some(p::Children), true, "Таблица из одинаковых ячеек.";
    Viewbox: Some(T::FrameworkElement), Some(p::Child), true, "Растягивает содержимое целиком, как картинку.";
    Calendar: Some(T::Control), None, true, "Календарь на месяц.";
    CalendarDay: Some(T::ButtonBase), Some(p::Content), false, "День календаря. Для стилей.";
    DatePicker: Some(T::Control), None, true, "Выбор даты в выпадающем календаре.";
    TimePicker: Some(T::Control), None, true, "Выбор времени.";
    ColorSpectrum: Some(T::FrameworkElement), None, true, "Поле цветов внутри шаблона ColorPicker.";
    ColorPicker: Some(T::Control), None, true, "Выбор цвета.";
    AutoSuggestBox: Some(T::Selector), Some(p::Items), true, "Поле ввода с подсказками из списка.";
    SplitView: Some(T::ContentControl), Some(p::Content), true, "Выдвижная боковая панель Pane и содержимое.";
    NavigationView: Some(T::Selector), Some(p::Content), true, "Боковое меню программы: пункты в NavigationView.MenuItems.";
    NavigationViewItem: Some(T::ListBoxItem), Some(p::Content), true, "Пункт бокового меню: Icon, подпись и страница Page.";
    InfoBar: Some(T::ContentControl), Some(p::Content), true, "Полоса сообщения: сведения, успех, предупреждение или ошибка.";
    ContentDialog: Some(T::ContentControl), Some(p::Content), true, "Диалог внутри окна.";
    WebView: Some(T::Control), None, true, "Веб-страница. Нужна возможность web у rustxaml; Windows и macOS.";
    MediaElement: Some(T::Control), None, true, "Видео или звук. Нужна возможность web у rustxaml; Windows и macOS.";
    DataGrid: Some(T::Selector), Some(p::Columns), true, "Таблица: строки из ItemsSource, столбцы — в DataGrid.Columns.";
    DataGridColumn: None, None, false, "Общий предок столбцов таблицы.";
    DataGridTextColumn: Some(T::DataGridColumn), None, true, "Столбец с текстом; двойной щелчок открывает правку.";
    DataGridCheckBoxColumn: Some(T::DataGridColumn), None, true, "Столбец с галочками.";
    DataGridTemplateColumn: Some(T::DataGridColumn), None, true, "Столбец с любым содержимым из CellTemplate.";
    DataGridRow: Some(T::ListBoxItem), Some(p::Content), false, "Строка таблицы. Для стилей.";
    DataGridCell: Some(T::ContentControl), Some(p::Content), false, "Ячейка таблицы. Для стилей.";
    DataGridColumnHeader: Some(T::ButtonBase), Some(p::Content), false, "Заголовок столбца. Для стилей.";
    DataGridCellsPresenter: Some(T::FrameworkElement), None, true, "Место для ячеек внутри шаблона строки таблицы.";
    DataGridColumnHeadersPresenter: Some(T::FrameworkElement), None, true, "Место для заголовков внутри шаблона таблицы.";
}

const ALIGN_X: Kind = Kind::Enum(&["Left", "Center", "Right", "Stretch"]);
const ALIGN_Y: Kind = Kind::Enum(&["Top", "Center", "Bottom", "Stretch"]);
const ORIENTATION: Kind = Kind::Enum(&["Vertical", "Horizontal"]);
const SCROLL: Kind = Kind::Enum(&["Auto", "Visible", "Hidden", "Disabled"]);
const PLACEMENT: Kind = Kind::Enum(&["Bottom", "Top", "Left", "Right", "Pointer", "MousePoint", "Window"]);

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
    ContextMenu "ContextMenu" false: Kind::Object, "", "", [FrameworkElement], "Меню по правой кнопке.";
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
    Child "Child" false: Kind::Object, "", "L", [Border Popup Viewbox], "Вложенный элемент.";
    Background "Background" false: Kind::Brush, "", "R", [Panel Border Control ContentPresenter TextPresenter Chart], "Фон.";
    ChartValues "Values" false: Kind::Text, "", "", [Chart], "Последние значения через пробел, самое новое в конце.";
    ChartCount "Count" false: Kind::Number, "0", "", [Chart], "Сколько значений пришло всего: по нему видно, на сколько сдвинуться.";
    ChartPoints "Points" false: Kind::Number, "60", "R", [Chart], "Сколько значений помещается по ширине.";
    ChartTop "Top" false: Kind::Number, "100", "", [Chart], "Значение у верхнего края.";
    ChartPeriod "Period" false: Kind::Number, "0", "", [Chart], "Секунд между значениями: график едет плавно. 0 - сдвигается с новым значением.";
    ChartGridBrush "GridBrush" false: Kind::Brush, "", "R", [Chart], "Цвет сетки.";
    ChartGridRows "GridRows" false: Kind::Number, "0", "R", [Chart], "На сколько частей делят высоту линии сетки.";
    ChartGridEvery "GridEvery" false: Kind::Number, "0", "R", [Chart], "Через сколько значений стоят вертикальные линии.";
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

    Text "Text" false: Kind::Text, "", "L", [TextBlock TextBox ComboBox AutoSuggestBox RichTextBox Run], "Текст.";
    Inlines "Inlines" false: Kind::Children, "", "L", [TextBlock Span], "Части текста: Run, Bold, Hyperlink.";
    Document "Document" false: Kind::Text, "", "L", [RichTextBox], "Текст с оформлением: <b>жирный</b>, <i>, <u>, <s>, <font size=20 color=#C00000>. В модели — String.";
    TextWrapping "TextWrapping" false: Kind::Enum(&["NoWrap", "Wrap"]), "NoWrap", "L", [TextBlock TextBox], "Перенос по словам.";
    TextTrimming "TextTrimming" false: Kind::Enum(&["None", "CharacterEllipsis"]), "None", "L", [TextBlock], "Многоточие вместо того, что не поместилось.";
    TextAlignment "TextAlignment" false: Kind::Enum(&["Left", "Center", "Right"]), "Left", "R", [TextBlock TextBox DataGridTextColumn], "Выравнивание строк.";
    LineHeight "LineHeight" false: Kind::Length, "Auto", "L", [TextBlock], "Высота строки.";
    TextDecorations "TextDecorations" false: Kind::Enum(&["None", "Underline", "Strikethrough"]), "None", "R", [TextBlock Span Run], "Подчёркивание или зачёркивание.";

    Source "Source" false: Kind::Image, "", "L", [Image], "Файл картинки, путь от этого .xaml.";
    Stretch "Stretch" false: Kind::Enum(&["None", "Fill", "Uniform", "UniformToFill"]), "Uniform", "L", [Image Path Viewbox], "Как занять место.";
    Fill "Fill" false: Kind::Brush, "", "R", [Shape], "Заливка.";
    Stroke "Stroke" false: Kind::Brush, "", "R", [Shape], "Цвет обводки.";
    StrokeThickness "StrokeThickness" false: Kind::Number, "1", "R", [Shape], "Толщина обводки.";
    RadiusX "RadiusX" false: Kind::Number, "0", "R", [Rectangle], "Скругление углов.";
    RadiusY "RadiusY" false: Kind::Number, "0", "R", [Rectangle], "Скругление углов.";
    Data "Data" false: Kind::Geometry, "", "L", [Path], "Контур: M0,0 L10,10.";

    Content "Content" false: Kind::Object, "", "L", [ContentControl ContentPresenter NavigationView], "Содержимое: текст, элемент или данные.";
    ContentTemplate "ContentTemplate" false: Kind::DataTemplate, "", "L", [ContentControl ContentPresenter], "Как показать данные из Content.";
    HorizontalContentAlignment "HorizontalContentAlignment" false: ALIGN_X, "Center", "L", [Control ContentPresenter], "Место содержимого по горизонтали.";
    VerticalContentAlignment "VerticalContentAlignment" false: ALIGN_Y, "Center", "L", [Control ContentPresenter], "Место содержимого по вертикали.";
    Template "Template" false: Kind::ControlTemplate, "", "L", [Control], "Из чего состоит контрол.";
    IsTabStop "IsTabStop" false: Kind::Bool, "True", "", [Control], "Получает ли фокус.";
    TabIndex "TabIndex" false: Kind::Number, "2147483647", "", [Control], "Порядок перехода по Tab.";
    Header "Header" false: Kind::Object, "", "L", [Slider TextBox RichTextBox PasswordBox ComboBox NumberBox DatePicker TimePicker AutoSuggestBox Expander GroupBox ToggleSwitch TabItem MenuItem TreeViewItem DataGridColumn], "Подпись контрола, вкладки, пункта, ветки или столбца.";
    PlaceholderText "PlaceholderText" false: Kind::Text, "", "L", [TextBox RichTextBox PasswordBox ComboBox NumberBox DatePicker TimePicker AutoSuggestBox], "Подсказка в пустом поле.";

    Command "Command" false: Kind::Command, "", "", [ButtonBase MenuItem], "Команда модели: {Binding Save}.";
    CommandParameter "CommandParameter" false: Kind::Object, "", "", [ButtonBase MenuItem], "Значение для команды.";
    NavigateUri "NavigateUri" false: Kind::Text, "", "", [HyperlinkButton Hyperlink], "Адрес, который откроется в браузере.";
    IsChecked "IsChecked" false: Kind::Bool, "False", "R", [ToggleButton MenuItem], "Включено ли.";
    GroupName "GroupName" false: Kind::Text, "", "", [RadioButton], "Группа; без неё — соседи по панели.";
    IsOn "IsOn" false: Kind::Bool, "False", "R", [ToggleSwitch], "Включён ли переключатель.";
    OnContent "OnContent" false: Kind::Object, "Вкл.", "L", [ToggleSwitch], "Подпись во включённом состоянии.";
    OffContent "OffContent" false: Kind::Object, "Откл.", "L", [ToggleSwitch], "Подпись в выключенном состоянии.";

    Minimum "Minimum" false: Kind::Number, "0", "L", [RangeBase], "Наименьшее значение.";
    Maximum "Maximum" false: Kind::Number, "100", "L", [RangeBase], "Наибольшее значение.";
    Value "Value" false: Kind::Number, "0", "L", [RangeBase NumberBox], "Значение.";
    SmallChange "SmallChange" false: Kind::Number, "1", "", [Slider NumberBox], "Шаг стрелками.";
    LargeChange "LargeChange" false: Kind::Number, "10", "", [Slider NumberBox], "Шаг клавишами PageUp и PageDown.";
    StepFrequency "StepFrequency" false: Kind::Number, "1", "", [Slider], "Шаг значений; 0 — плавно.";
    IsIndeterminate "IsIndeterminate" false: Kind::Bool, "False", "R", [ProgressBar ProgressRing], "Время выполнения неизвестно.";
    IsActive "IsActive" false: Kind::Bool, "True", "R", [ProgressRing], "Показывать ли кольцо.";

    IsReadOnly "IsReadOnly" false: Kind::Bool, "False", "", [TextBox RichTextBox DataGrid DataGridColumn], "Только чтение.";
    AcceptsReturn "AcceptsReturn" false: Kind::Bool, "False", "", [TextBox], "Несколько строк.";
    MaxLength "MaxLength" false: Kind::Number, "0", "", [TextBox PasswordBox], "Наибольшая длина; 0 — без ограничения.";
    Password "Password" false: Kind::Text, "", "R", [PasswordBox], "Введённый пароль.";
    PasswordChar "PasswordChar" false: Kind::Text, "●", "R", [PasswordBox], "Чем заменять знаки.";
    SelectionBrush "SelectionBrush" false: Kind::Brush, "#0078D4", "R", [TextBox PasswordBox RichTextBox TextPresenter], "Цвет выделения.";
    HasText "HasText" false: Kind::Bool, "False", "", [TextBox PasswordBox RichTextBox], "Введено ли что-нибудь. Для триггеров.";
    HasError "HasError" false: Kind::Bool, "False", "", [TextBox], "Введённое не подошло модели. Для триггеров.";

    Items "Items" false: Kind::Children, "", "L", [ItemsControl], "Строки, написанные в разметке.";
    ItemsSource "ItemsSource" false: Kind::Items, "", "L", [ItemsControl], "Список модели: {Binding Tasks}.";
    ItemTemplate "ItemTemplate" false: Kind::DataTemplate, "", "L", [ItemsControl], "Как показать один элемент.";
    ItemsPanel "ItemsPanel" false: Kind::ControlTemplate, "", "L", [ItemsControl], "Панель для строк. По умолчанию — столбик, в котором создаются только видимые.";
    DisplayMemberPath "DisplayMemberPath" false: Kind::Text, "", "L", [ItemsControl], "Поле, которое показать вместо шаблона.";
    ItemContainerStyle "ItemContainerStyle" false: Kind::Style, "", "L", [ItemsControl], "Стиль строк: например, привязка IsExpanded у веток дерева.";
    HasItems "HasItems" false: Kind::Bool, "False", "L", [MenuItem TreeViewItem], "Есть ли вложенные. Для триггеров.";
    SelectedIndex "SelectedIndex" false: Kind::Number, "-1", "R", [Selector], "Выбранная строка, с нуля; -1 — ничего.";
    IsSelected "IsSelected" false: Kind::Bool, "False", "R", [ListBoxItem TreeViewItem CalendarDay], "Выбрана ли строка.";
    IsDropDownOpen "IsDropDownOpen" false: Kind::Bool, "False", "", [ComboBox DatePicker TimePicker AutoSuggestBox], "Раскрыт ли список.";
    MaxDropDownHeight "MaxDropDownHeight" false: Kind::Number, "300", "L", [ComboBox AutoSuggestBox], "Наибольшая высота списка.";
    SelectionBoxItem "SelectionBoxItem" false: Kind::Object, "", "L", [ComboBox], "Выбранная строка. Для шаблона.";

    SelectedContent "SelectedContent" false: Kind::Object, "", "L", [TabControl NavigationView], "Содержимое выбранной вкладки. Для шаблона.";
    TabContentTemplate "ContentTemplate" false: Kind::DataTemplate, "", "L", [TabControl], "Как показать содержимое вкладки, если вкладки из ItemsSource.";
    TabStripPlacement "TabStripPlacement" false: Kind::Enum(&["Top", "Bottom"]), "Top", "L", [TabControl], "Где стоят заголовки вкладок.";
    HeaderTemplate "HeaderTemplate" false: Kind::DataTemplate, "", "L", [TabItem MenuItem TreeViewItem Expander GroupBox], "Как показать данные из Header.";

    MenuIcon "Icon" false: Kind::Object, "", "L", [MenuItem NavigationViewItem], "Значок слева: Path, Image или текст.";
    InputGestureText "InputGestureText" false: Kind::Text, "", "L", [MenuItem], "Горячая клавиша: Ctrl+S, Ctrl+Shift+N, F5, Delete. Показывается и работает.";
    IsCheckable "IsCheckable" false: Kind::Bool, "False", "", [MenuItem], "Щелчок ставит и снимает галочку.";
    IsSubmenuOpen "IsSubmenuOpen" false: Kind::Bool, "False", "", [MenuItem], "Раскрыто ли подменю.";
    IsHighlighted "IsHighlighted" false: Kind::Bool, "False", "R", [MenuItem], "Пункт под мышью или выбран клавишами. Для триггеров.";
    IsTopLevel "IsTopLevel" false: Kind::Bool, "False", "L", [MenuItem], "Пункт стоит в строке меню. Для триггеров.";

    IsExpanded "IsExpanded" false: Kind::Bool, "False", "L", [TreeViewItem Expander], "Раскрыто ли содержимое.";
    Indent "Indent" false: Kind::Thickness, "0", "L", [TreeViewItem], "Отступ по глубине. Для шаблона.";

    Columns "Columns" false: Kind::Children, "", "L", [DataGrid], "Столбцы таблицы.";
    ColumnWidth "Width" false: Kind::GridLengths, "Auto", "L", [DataGridColumn], "Ширина: 120, Auto — по содержимому, * или 2* — доля остатка.";
    Binding "Binding" false: Kind::Binding, "", "", [DataGridTextColumn DataGridCheckBoxColumn], "Поле строки: {Binding Name}.";
    CellTemplate "CellTemplate" false: Kind::DataTemplate, "", "L", [DataGridTemplateColumn], "Как показать ячейку.";
    SortMemberPath "SortMemberPath" false: Kind::Text, "", "", [DataGridColumn], "Поле для сортировки; без него — поле из Binding.";
    CanUserSort "CanUserSort" false: Kind::Bool, "True", "", [DataGridColumn], "Сортировать ли щелчком по заголовку.";
    CanUserResize "CanUserResize" false: Kind::Bool, "True", "", [DataGridColumn], "Менять ли ширину мышью.";
    CanUserSortColumns "CanUserSortColumns" false: Kind::Bool, "True", "", [DataGrid], "Сортировать ли щелчком по заголовкам.";
    CanUserResizeColumns "CanUserResizeColumns" false: Kind::Bool, "True", "", [DataGrid], "Менять ли ширину столбцов мышью.";
    HeadersVisibility "HeadersVisibility" false: Kind::Enum(&["Column", "None"]), "Column", "L", [DataGrid], "Показывать ли заголовки столбцов.";
    AlternatingRowBackground "AlternatingRowBackground" false: Kind::Brush, "", "R", [DataGrid], "Фон строк через одну.";
    IsAlternate "IsAlternate" false: Kind::Bool, "False", "R", [DataGridRow], "Строка чётная по счёту. Для триггеров.";
    SortDirection "SortDirection" false: Kind::Enum(&["None", "Ascending", "Descending"]), "None", "R", [DataGridColumnHeader], "Направление сортировки. Для триггеров.";
    IsCurrent "IsCurrent" false: Kind::Bool, "False", "R", [DataGridCell], "Текущая ячейка выбранной строки. Для триггеров.";
    IsEditing "IsEditing" false: Kind::Bool, "False", "L", [DataGridCell], "Ячейка правится. Для триггеров.";

    CanUserReorderColumns "CanUserReorderColumns" false: Kind::Bool, "True", "", [DataGrid], "Переставлять ли столбцы мышью.";
    FrozenColumnCount "FrozenColumnCount" false: Kind::Number, "0", "L", [DataGrid], "Сколько первых столбцов не уезжает при прокрутке вбок.";
    SelectionMode "SelectionMode" false: Kind::Enum(&["Single", "Multiple", "Extended"]), "Single", "", [ListBox DataGrid], "Multiple — щелчок добавляет, Extended — с Ctrl и Shift.";
    IsEditable "IsEditable" false: Kind::Bool, "False", "L", [ComboBox], "Можно ли вписать своё значение.";

    ResizeDirection "ResizeDirection" false: Kind::Enum(&["Auto", "Columns", "Rows"]), "Auto", "", [GridSplitter], "Что двигать; Auto — по форме границы.";
    NumberMinimum "Minimum" false: Kind::Number, "-Infinity", "", [NumberBox], "Наименьшее значение.";
    NumberMaximum "Maximum" false: Kind::Number, "Infinity", "", [NumberBox], "Наибольшее значение.";
    DecimalPlaces "DecimalPlaces" false: Kind::Length, "Auto", "", [NumberBox], "Знаков после запятой; Auto — сколько есть.";
    UniformRows "Rows" false: Kind::Number, "0", "L", [UniformGrid], "Число строк; 0 — подобрать.";
    UniformColumns "Columns" false: Kind::Number, "0", "L", [UniformGrid], "Число столбцов; 0 — подобрать.";

    SelectedDate "SelectedDate" false: Kind::Text, "", "L", [Calendar DatePicker], "Выбранная дата: 2026-12-31. В модели — Date, Option<Date> или String.";
    DisplayDate "DisplayDate" false: Kind::Text, "", "", [Calendar DatePicker], "Какой месяц показан.";
    MinDate "MinDate" false: Kind::Text, "", "", [Calendar DatePicker], "Самая ранняя дата: 2026-01-01.";
    MaxDate "MaxDate" false: Kind::Text, "", "", [Calendar DatePicker], "Самая поздняя дата.";
    IsToday "IsToday" false: Kind::Bool, "False", "R", [CalendarDay], "Сегодня. Для триггеров.";
    IsOutside "IsOutside" false: Kind::Bool, "False", "R", [CalendarDay], "День соседнего месяца. Для триггеров.";
    SelectedTime "SelectedTime" false: Kind::Text, "", "L", [TimePicker], "Выбранное время: 09:30.";
    MinuteIncrement "MinuteIncrement" false: Kind::Number, "5", "", [TimePicker], "Шаг минут в списке.";
    ShownValue "ShownValue" false: Kind::Text, "", "L", [DatePicker TimePicker], "Что написано в поле. Для шаблона.";
    PickedColor "Color" false: Kind::Brush, "White", "R", [ColorPicker], "Выбранный цвет.";
    IsAlphaEnabled "IsAlphaEnabled" false: Kind::Bool, "False", "L", [ColorPicker], "Выбирать ли прозрачность.";
    Channel "Channel" false: Kind::Enum(&["Field", "Hue", "Alpha"]), "Field", "R", [ColorSpectrum], "Что показывает поле цветов. Для шаблона.";

    Pane "Pane" false: Kind::Object, "", "L", [SplitView], "Содержимое боковой панели.";
    IsPaneOpen "IsPaneOpen" false: Kind::Bool, "True", "L", [SplitView NavigationView], "Раскрыта ли боковая панель.";
    DisplayMode "DisplayMode" false: Kind::Enum(&["Inline", "Overlay", "CompactInline", "CompactOverlay"]), "Inline", "L", [SplitView], "Сдвигает панель содержимое или ложится сверху.";
    OpenPaneLength "OpenPaneLength" false: Kind::Number, "260", "L", [SplitView NavigationView], "Ширина раскрытой панели.";
    CompactPaneLength "CompactPaneLength" false: Kind::Number, "48", "L", [SplitView NavigationView], "Ширина свёрнутой панели.";
    PaneTitle "PaneTitle" false: Kind::Text, "", "L", [NavigationView], "Название над пунктами.";
    PaneDisplayMode "PaneDisplayMode" false: Kind::Enum(&["Auto", "Left", "LeftCompact"]), "Auto", "", [NavigationView], "Auto сворачивает меню в узком окне.";
    PaneFooter "PaneFooter" false: Kind::Object, "", "L", [NavigationView], "Что стоит под пунктами.";
    Page "Page" false: Kind::Object, "", "L", [NavigationViewItem], "Страница, которую показывает пункт.";

    Message "Message" false: Kind::Text, "", "L", [InfoBar], "Текст сообщения.";
    Severity "Severity" false: Kind::Enum(&["Informational", "Success", "Warning", "Error"]), "Informational", "R", [InfoBar], "Важность: цвет и значок.";
    IsClosable "IsClosable" false: Kind::Bool, "True", "L", [InfoBar], "Есть ли крестик.";
    PrimaryButtonText "PrimaryButtonText" false: Kind::Text, "", "L", [ContentDialog], "Главная кнопка; пусто — её нет.";
    SecondaryButtonText "SecondaryButtonText" false: Kind::Text, "", "L", [ContentDialog], "Вторая кнопка; пусто — её нет.";
    CloseButtonText "CloseButtonText" false: Kind::Text, "", "L", [ContentDialog], "Кнопка отмены; пусто — её нет. Её же нажимает Esc.";
    IsPrimaryButtonEnabled "IsPrimaryButtonEnabled" false: Kind::Bool, "True", "", [ContentDialog], "Доступна ли главная кнопка.";

    WebSource "Source" false: Kind::Text, "", "L", [WebView MediaElement], "Адрес страницы; у MediaElement — адрес или файл.";
    Html "Html" false: Kind::Text, "", "", [WebView], "Готовая страница вместо адреса.";
    AutoPlay "AutoPlay" false: Kind::Bool, "True", "", [MediaElement], "Начинать ли сразу.";
    IsLooping "IsLooping" false: Kind::Bool, "False", "", [MediaElement], "Повторять ли сначала.";
    AreTransportControlsEnabled "AreTransportControlsEnabled" false: Kind::Bool, "True", "", [MediaElement], "Показывать ли кнопки проигрывателя.";
    Volume "Volume" false: Kind::Number, "1", "", [MediaElement], "Громкость от 0 до 1.";

    HorizontalScrollBarVisibility "HorizontalScrollBarVisibility" false: SCROLL, "Disabled", "L", [ScrollViewer ListBox TextBox DataGrid TreeView], "Прокрутка вбок.";
    VerticalScrollBarVisibility "VerticalScrollBarVisibility" false: SCROLL, "Auto", "L", [ScrollViewer ListBox TextBox RichTextBox DataGrid TreeView], "Прокрутка вниз.";
    IsOpen "IsOpen" false: Kind::Bool, "False", "L", [Popup InfoBar ContentDialog], "Показан ли.";
    Placement "Placement" false: PLACEMENT, "Bottom", "L", [Popup ToolTip], "С какой стороны от владельца.";

    Title "Title" false: Kind::Text, "", "L", [Window InfoBar ContentDialog], "Заголовок.";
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
    Click "" [ButtonBase MenuItem Hyperlink] "Кнопка или пункт меню нажаты.";
    Checked "" [ToggleButton MenuItem] "Включено.";
    Unchecked "" [ToggleButton MenuItem] "Выключено.";
    Toggled "" [ToggleSwitch] "Переключатель изменился.";
    ValueChanged "" [RangeBase NumberBox] "Изменилось значение.";
    TextChanged "" [TextBox RichTextBox ComboBox AutoSuggestBox] "Изменился текст.";
    PasswordChanged "" [PasswordBox] "Изменился пароль.";
    SelectionChanged "SelectedItemChanged" [Selector TreeView] "Выбрана другая строка, вкладка или ветка.";
    Expanded "" [TreeViewItem Expander] "Раскрыто.";
    Collapsed "" [TreeViewItem Expander] "Свёрнуто.";
    SubmenuOpened "" [MenuItem] "Подменю раскрыто.";
    SubmenuClosed "" [MenuItem] "Подменю закрыто.";
    Opened "" [ContextMenu ContentDialog] "Меню или диалог показаны.";
    DateChanged "SelectedDateChanged" [Calendar DatePicker] "Выбрана другая дата.";
    TimeChanged "SelectedTimeChanged" [TimePicker] "Выбрано другое время.";
    ColorChanged "" [ColorPicker] "Выбран другой цвет.";
    QuerySubmitted "" [AutoSuggestBox] "Нажат Enter или выбрана подсказка.";
    PrimaryButtonClick "" [ContentDialog] "Нажата главная кнопка; e.cancel() оставит диалог открытым.";
    SecondaryButtonClick "" [ContentDialog] "Нажата вторая кнопка.";
    CloseButtonClick "" [ContentDialog] "Нажата отмена или Esc.";
    NavigationCompleted "" [WebView] "Страница загружена; e.text() — её адрес.";
    WebMessageReceived "" [WebView] "Страница вызвала window.ipc.postMessage(текст); e.text() — этот текст.";
    MediaOpened "" [MediaElement] "Видео готово к показу.";
    MediaEnded "" [MediaElement] "Видео кончилось.";
    MediaFailed "" [MediaElement] "Видео не открылось.";
    ColumnReordered "" [DataGrid] "Столбец переставили мышью.";
    CellEditEnded "CellEditEnding" [DataGrid] "Ячейку поправили, новое значение уже в модели.";
    Sorted "Sorting" [DataGrid] "Строки пересортированы щелчком по заголовку.";
    DropDownOpened "" [ComboBox DatePicker TimePicker AutoSuggestBox] "Список раскрыт.";
    DropDownClosed "" [ComboBox DatePicker TimePicker AutoSuggestBox] "Список закрыт.";
    Closing "" [Window] "Окно закрывается; e.cancel() оставит его открытым.";
    Closed "" [Window InfoBar ContentDialog] "Закрыто.";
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
            "MenuBar" => "Menu",
            "MenuFlyout" => "ContextMenu",
            "MenuFlyoutItem" | "MenuFlyoutSubItem" | "MenuBarItem" | "ToggleMenuFlyoutItem" => "MenuItem",
            "MenuFlyoutSeparator" => "Separator",
            "ToggleSwitchButton" => "ToggleSwitch",
            _ => name,
        };
        T::ALL.iter().copied().find(|t| t.name() == name)
    }
}

/// Свойство типа по имени в разметке: `Width`, а для чужих — `Grid.Row`.
pub fn find_prop(ty: T, name: &str) -> Option<Prop> {
    // Имя из WinUI.
    if ty == T::NavigationView && matches!(name, "MenuItems" | "NavigationView.MenuItems") {
        return Some(p::Items);
    }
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
            (T::MenuItem, Event::Click),
            (T::TreeView, Event::SelectionChanged),
            (T::AutoSuggestBox, Event::QuerySubmitted),
            (T::NumberBox, Event::ValueChanged),
            (T::Calendar, Event::DateChanged),
            (T::DatePicker, Event::DateChanged),
            (T::TimePicker, Event::TimeChanged),
            (T::ColorPicker, Event::ColorChanged),
            (T::ContentDialog, Event::PrimaryButtonClick),
            (T::WebView, Event::NavigationCompleted),
            (T::MediaElement, Event::MediaEnded),
            (T::InfoBar, Event::Closed),
            (T::Expander, Event::Expanded),
            (T::Hyperlink, Event::Click),
            (T::RichTextBox, Event::TextChanged),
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
