# RustXaml

Окна на Rust с разметкой XAML: синтаксис, стили и привязки как в WPF и WinUI 3. Работает рядом
с RustForms и от него не зависит.

| Тёмная тема и Mica | Светлая тема |
|---|---|
| ![Тёмная тема](xaml-dark.png) | ![Светлая тема](xaml-light.png) |

## Начало

В RustRover: **New Project → RustXaml**. Из командной строки:

```
rustxaml-preview project my-app
cd my-app
cargo run
```

Окно — это два файла. Разметка `main_window.xaml`:

```xml
<Window x:Class="MainWindow" x:DataType="MainViewModel" Title="Привет" Width="480" Height="320"
        xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml">
  <StackPanel Margin="24" Spacing="12">
    <TextBlock Text="{Binding Greeting}" Style="{StaticResource TitleTextBlockStyle}"/>
    <TextBox x:Name="NameBox" Text="{Binding Name}"/>
    <Button Content="Сохранить" Style="{StaticResource AccentButtonStyle}" Click="save_click"/>
  </StackPanel>
</Window>
```

Код `main_window.rs`:

```rust
use rustxaml::prelude::*;

#[derive(Default, ViewModel)]
pub struct MainViewModel {
    greeting: String,
    name: String,
}

#[xaml("main_window.xaml")]
pub struct MainWindow {
    vm: MainViewModel,
}

impl MainWindow {
    fn save_click(&mut self, _e: &RoutedArgs) {
        self.vm.greeting = format!("Привет, {}!", self.vm.name); // экран обновится сам
        self.name_box.set_text("");
    }
}
```

- `#[xaml]` добавляет поле для каждого `x:Name` (`NameBox` → `name_box`) и поле `window`.
- Поле `vm` — данные для привязок. Менять его можно обычным присваиванием, уведомления не нужны.
- Опечатка в теге, свойстве, имени обработчика или поле модели — ошибка сборки со строкой
  `.xaml`.

## Привязки

| Запись | Что делает |
|---|---|
| `{Binding User.Name}` | Поле модели; у полей ввода — в обе стороны |
| `{Binding Tasks[0].Title}` | Элемент списка |
| `{Binding Age, Mode=OneWay}` | `OneWay`, `TwoWay`, `OneTime` |
| `{Binding !IsBusy}` | Отрицание |
| `{Binding Price, StringFormat='{}{0:N2} ₽'}` | `F1`, `N0`, `P0`, `D3` |
| `{Binding Value, ElementName=Slider}`, `{Binding #Slider.Value}` | Свойство другого элемента |
| `{Binding Tag, RelativeSource={RelativeSource AncestorType=ListBox}}` | Также `Self`, `TemplatedParent` |
| `{Binding Page, Converter=Equals, ConverterParameter=1}` | Также `Not`, `IsNull`, `IsNotNull`, `ToUpper`, `ToLower`; свои — `App::converter` |
| `{Binding Name, UpdateSourceTrigger=LostFocus}` | Записать, когда поле потеряет фокус |

`Visibility` принимает и `bool`. Если введённое не подходит полю модели (буквы вместо числа),
модель не меняется, а у `TextBox` включается `HasError`.

Команды и вычисляемые поля:

```rust
#[commands]
impl TodoModel {
    fn add(&mut self) { … }                      // Command="{Binding Add}"
    fn can_add(&self) -> bool { … }              // доступна ли команда
    fn remove(&mut self, index: usize) { … }     // внутри строки списка номер придёт сам
    #[computed]
    fn total(&self) -> usize { self.tasks.len() } // {Binding Total}
}
```

## Что поддерживается

**Панели:** `Grid` (`Auto`, `*`, `2*`, пиксели, промежутки), `GridSplitter`, `StackPanel`,
`DockPanel`, `WrapPanel`, `UniformGrid`, `Canvas`, `Border`, `Viewbox`, `ScrollViewer`, `SplitView`,
`GroupBox`, `Expander`.

**Контролы:** `TextBlock`, `Button`, `RepeatButton`, `ToggleButton`, `HyperlinkButton`,
`TextBox`, `PasswordBox`, `CheckBox`, `RadioButton`, `ToggleSwitch`, `Slider`, `ProgressBar`,
`ProgressRing`, `ComboBox`, `ListBox`, `ItemsControl`, `Image` (PNG и JPEG), `ToolTip`, `Popup`,
`Rectangle`, `Ellipse`, `Path`, `Chart`, `TabControl`, `Menu`, `ContextMenu`, `TreeView`, `DataGrid`,
`NumberBox`, `DatePicker`, `TimePicker`, `Calendar`, `ColorPicker`, `AutoSuggestBox`, `RichTextBox`,
`NavigationView`, `ToolBar`, `StatusBar`, `InfoBar`, `ContentDialog`, `WebView`, `MediaElement`.
Длинные списки и таблицы создают только видимые строки.

**Оформление:** `Style` с `BasedOn`, неявные стили, `ControlTemplate`, `DataTemplate`, `Trigger`,
`MultiTrigger`, `DataTrigger`, `ResourceDictionary` с `MergedDictionaries` и
`ThemeDictionaries`, градиенты, тени (`BoxShadow="0 8 16 #40000000"`), преобразования
(`RenderTransform="rotate(5) scale(1.1)"`), плавные переходы:

```xml
<Border.Transitions>
  <BrushTransition Property="Background" Duration="0:0:0.1"/>
</Border.Transitions>
```

Живой график едет влево, пока приходят значения; за сдвиг платит только дорисованный край:

```xml
<Chart Values="{Binding Load}" Count="{Binding Samples}" Top="100" Points="120" Period="1"
       Fill="#404C9AE6" Stroke="#4C9AE6" GridBrush="Gray" GridRows="4" GridEvery="20" Background="White"/>
```

`Values` — последние значения через пробел (на одно-два больше, чем `Points`), `Count` — сколько
их пришло всего. `Period` — секунд между значениями, 0 — без плавности. Фон — сплошной.

Имена цветов и стилей темы — как в WinUI 3: `AccentButtonStyle`, `TitleTextBlockStyle`,
`CardBackgroundFillColorDefaultBrush`, `TextFillColorSecondaryBrush`. Акцентный цвет в Windows
берётся из системы. Тему меняет `self.window.set_theme(Theme::Dark)`, фон Windows 11 включает
`SystemBackdrop="Mica"`.

Общие стили программы: `App::new().resources(resources!("app.xaml")).run(MainWindow::load())`.

## Вкладки, меню, дерево, таблица

```xml
<TabControl><TabItem Header="Общие"><Grid/></TabItem></TabControl>

<Menu>
  <MenuItem Header="Файл">
    <MenuItem Header="Сохранить" InputGestureText="Ctrl+S" Command="{Binding Save}"/>
    <Separator/>
    <MenuItem Header="Перенос строк" IsCheckable="True" IsChecked="{Binding Wrap}"/>
  </MenuItem>
</Menu>

<Button.ContextMenu><ContextMenu><MenuItem Header="Копировать" Click="copy"/></ContextMenu></Button.ContextMenu>
```

`InputGestureText` не только показывает сочетание, но и включает его: `Ctrl`, `Shift`, буквы,
`F1`–`F12`, `Delete`; `Alt` не поддерживается. В меню правой кнопки оно действует, пока фокус на
элементе этого меню. `F10` открывает строку меню.

Дерево — вложенные `TreeViewItem` или модель:

```xml
<TreeView x:Name="Tree" ItemsSource="{Binding Folders}">
  <TreeView.ItemContainerStyle>
    <Style TargetType="TreeViewItem"><Setter Property="IsExpanded" Value="{Binding Open}"/></Style>
  </TreeView.ItemContainerStyle>
  <TreeView.ItemTemplate>
    <HierarchicalDataTemplate ItemsSource="{Binding Inner}"><TextBlock Text="{Binding Title}"/></HierarchicalDataTemplate>
  </TreeView.ItemTemplate>
</TreeView>
```

`self.tree.selected_path()` отдаёт номера по уровням: `[2, 0]` — первая ветка внутри третьей.
Ветки создаются при раскрытии, а раскрытые — все сразу.

Таблица:

```xml
<DataGrid x:Name="Goods" ItemsSource="{Binding Goods}">
  <DataGrid.Columns x:DataType="Good">
    <DataGridTextColumn Header="Товар" Binding="{Binding Name}" Width="*"/>
    <DataGridCheckBoxColumn Header="Заказан" Binding="{Binding Ordered}"/>
    <DataGridTemplateColumn Header="Запас" Width="130" SortMemberPath="Count">
      <DataGridTemplateColumn.CellTemplate><DataTemplate><ProgressBar Value="{Binding Count}"/></DataTemplate></DataGridTemplateColumn.CellTemplate>
    </DataGridTemplateColumn>
  </DataGrid.Columns>
</DataGrid>
```

- Щелчок по заголовку сортирует. Порядок в модели не меняется, а `selected_index()` и `e.index()` —
  всегда номера в модели: `self.vm.goods[index]`.
- Край заголовка меняет ширину, двойной щелчок по нему подбирает её под содержимое.
- Правка: двойной щелчок, `F2` или просто печать. `Enter` записывает и идёт ниже, `Tab` — вправо,
  `Esc` отменяет. Неподходящее (буквы вместо числа) не записывается. После записи — `CellEditEnded`.
- `IsReadOnly` запрещает правку таблицы или столбца. Столбцы нужно перечислить: сами они не создаются.

## Дата, текст, диалоги

**Дата.** `SelectedDate` привязывается к полю `Date`, `Option<Date>` или `String` (`2026-12-31`):

```rust
#[derive(Default, ViewModel)]
pub struct Trip { start: Option<Date>, days: u32 }   // <DatePicker SelectedDate="{Binding Start}"/>
```

`Date` умеет `today()`, `add_days`, `add_months`, `days_since`, `weekday`. Время в `TimePicker` — строка
`09:30`, цвет в `ColorPicker` — строка `#0078D4`.

**Части текста** — внутри `TextBlock`:

```xml
<TextBlock>Привет, <Bold><Run Text="{Binding Name}"/></Bold>! <Hyperlink Click="more">Подробнее</Hyperlink></TextBlock>
```

**`RichTextBox`** хранит оформление прямо в строке модели: `<b>`, `<i>`, `<u>`, `<s>`,
`<font size=20 color=#C00000>`. Работают Ctrl+B, Ctrl+I, Ctrl+U; из кода — `toggle_bold()`,
`format(|f| f.size = Some(24.0))`. Списков, таблиц и картинок внутри текста нет, вставка — без
оформления.

**Диалог внутри окна.** `self.ask.show()`; кнопка закрывает его сама, а `e.cancel()` в обработчике
оставляет открытым:

```xml
<ContentDialog x:Name="Ask" Title="Удалить?" PrimaryButtonText="Да" CloseButtonText="Нет" PrimaryButtonClick="delete"/>
```

**Боковое меню:** `NavigationViewItem.Page` — страница пункта; пункт без неё показывает общее
содержимое `NavigationView`. В узком окне меню сворачивается само (`PaneDisplayMode="Auto"`).

**Несколько строк:** `SelectionMode="Extended"` у `ListBox` и `DataGrid`, номера — `selected_indices()`.
Столбцы таблицы переставляются мышью, `FrozenColumnCount` держит первые на месте.

**Веб-страница и видео** — `WebView` и `MediaElement`, отдельной возможностью:

```toml
rustxaml = { …, features = ["web"] }
```

Рисует их движок системы: WebView2 в Windows, WKWebView в macOS. В Linux на их месте только рамка с
адресом. Они лежат поверх всего в окне, поэтому под раскрытым меню прячутся. Страница пишет программе
через `window.ipc.postMessage("текст")` → `WebMessageReceived`, программа странице — `eval("…")`.
Пример: `cargo run -p xaml-web -- видео.mp4`.

## Чем отличается от WPF

- Это подмножество: готовый файл WPF без правок может не открыться. Неизвестное — всегда ошибка.
- `x:Name` внутри шаблона не становится полем структуры.
- Триггеры шаблона важнее значений из `Style`, как в WinUI: свой `Background` у кнопки при
  наведении сменится цветом темы, если не задать свой `Template`.
- `Storyboard` пока нет.
- Полупрозрачная группа: `Opacity` умножается на каждый элемент внутри, а не на готовую картинку.

## Свой контрол

`card.xaml` и `card.rs` рядом с окном:

```xml
<UserControl x:Class="Card" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml">
  <x:Members><x:Property Name="Title" Type="Text" Default="Без имени"/></x:Members>
  <Border Style="{StaticResource CardStyle}">
    <TextBlock Text="{TemplateBinding Title}"/>
  </Border>
</UserControl>
```

```rust
#[xaml("card.xaml")]
#[derive(Default)]
pub struct Card {}
```

В окне: `xmlns:local="using:crate::card"` и `<local:Card Title="{Binding Name}"/>`.

## Окно из кода

| Вызов | Что делает |
|---|---|
| `self.window.message_box(…)`, `confirm`, `open_file`, `save_file` | Системные диалоги |
| `self.window.show(Other::load())` | Ещё одно окно |
| `self.window.show_dialog(Other::load(), \|me: &mut MainWindow, dialog, ok\| …)` | Диалог; согласие — `self.window.accept()` |
| `self.window.every(Duration::from_millis(30), \|me: &mut MainWindow\| …)` | Таймер; `after` — один раз |
| `self.window.add_image("имя", image)` | Картинка из памяти: её показывает `Source` с этим именем |
| `self.window.is_minimized()` | Окно свёрнуто (FossAi): данные можно не готовить |
| `self.window.dispatcher().post(\|me: &mut MainWindow\| …)` | Работа из другого потока |

## Живой просмотр

В RustRover файл `.xaml` открывается рядом с картинкой окна: она обновляется при наборе, щелчок
находит тег, двойной щелчок создаёт обработчик. Данные для просмотра — в файле
`main_window.design.json`. Запущенная отладочная программа сама подхватывает сохранённый
`.xaml`, данные модели при этом остаются.

### Дизайнер мышью

Окна **RustForms Toolbox** и **RustForms Properties** работают и для `.xaml`:

- Элемент из Toolbox перетаскивают на окно, либо щёлкают по нему и затем по месту, либо щёлкают
  дважды — он встанет внутрь выбранного.
- Выбранный элемент двигают мышью или за синюю ручку над ним (удобно для панелей), за квадратики
  меняют размер. В `Grid` меняются `Margin` и ячейка, в `Canvas` — координаты, в `StackPanel` и
  `WrapPanel` — порядок. Элемент можно унести в другую панель.
- Края прилипают к соседям; `Alt` это отключает. Стрелки двигают на точку, с `Shift` — на десять,
  `Delete` удаляет, `Ctrl+D` копирует, `Esc` выбирает внешний элемент.
- Properties показывает записанное в разметке жирным, а действующее само по себе — бледным. В
  значение можно вписать привязку: `{Binding Name}`. «Сбросить» — в меню правой кнопки. Двойной
  щелчок по имени события создаёт метод.

- Щелчок с `Ctrl` или `Shift` выбирает несколько элементов: они двигаются, удаляются и получают
  свойства вместе, а кнопка «Выровнять» ставит их по последнему выбранному.
- У выбранного `Grid` границы строк и столбцов тянут мышью. Щелчок по голубой полоске сверху или
  слева добавляет границу, двойной щелчок по границе убирает её.
- Свои контролы из той же папки — в группе «Свои»; нужный `xmlns` допишется сам.

Меняются только нужные атрибуты: остальной текст, отступы и комментарии остаются как были.
Отмена — обычная, `Ctrl+Z` в редакторе. Пока в разметке ошибка, мышью ничего не меняется.

Без IDE: `rustxaml-preview render main_window.xaml снимок.png --dark --scale 2`.

## Отрисовка

Рисует видеокарта (Direct3D 12, Vulkan, Metal), а без неё — процессор, картинка та же.
Переменная среды `RUSTXAML_RENDERER=cpu` или `gpu` выбирает вручную. Программа только с
процессорной отрисовкой меньше:

```toml
rustxaml = { …, default-features = false }
```
