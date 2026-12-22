//! Составные контролы: числа, даты, цвет, подсказки, боковое меню, диалоги.

use rustxaml::{
    Backend, Bindable, Date, Host, Key, Modifiers, ViewModel,
    preview::{Preview, PreviewOptions, preview},
};

const CTRL: Modifiers = Modifiers { shift: false, command: true };
const SHIFT: Modifiers = Modifiers { shift: true, command: false };

fn show(text: &str) -> Preview {
    show_with(text, PreviewOptions { dark: Some(false), ..Default::default() })
}

fn show_model(text: &str, model: impl Bindable + 'static) -> Preview {
    show_with(text, PreviewOptions { model: Some(Box::new(model)), dark: Some(false), ..Default::default() })
}

fn show_with(text: &str, options: PreviewOptions) -> Preview {
    let window = format!("<Window Width=\"600\" Height=\"420\">{text}</Window>");
    match preview("w.xaml", move |p| (p == "w.xaml").then(|| window.clone()), options) {
        Ok(p) => p,
        Err(errors) => panic!("{}", errors.iter().map(|e| format!("{e}\n")).collect::<String>()),
    }
}

fn click(host: &mut Host, name: &str) {
    let e = host.element(name);
    assert!(e.exists(), "нет элемента {name}");
    let at = e.window_position();
    host.click(at.x + e.width() / 2.0, at.y + e.height() / 2.0);
}

/// Щелчок относительно левого верхнего угла элемента.
fn click_in(host: &mut Host, name: &str, x: f32, y: f32) {
    let at = host.element(name).window_position();
    host.click(at.x + x, at.y + y);
}

fn shot(host: &mut Host, name: &str) {
    host.tick(50.0);
    host.tick(60.0);
    if let Ok(dir) = std::env::var("RUSTXAML_SNAPSHOT") {
        std::fs::write(format!("{dir}/{name}.png"), host.render(Backend::Cpu).to_png()).unwrap();
    }
}

fn shown(host: &Host, name: &str, prop: &str) -> String {
    host.element(name).get(prop).shown()
}

#[test]
fn simple_containers() {
    let mut p = show(
        r#"<DockPanel>
  <ToolBar DockPanel.Dock="Top"><Button x:Name="save" Content="Сохранить" Click="save"/><Separator/><ToggleButton x:Name="bold" Content="Ж"/></ToolBar>
  <StatusBar DockPanel.Dock="Bottom"><TextBlock x:Name="left" Text="Готово"/><TextBlock x:Name="right" DockPanel.Dock="Right" Text="Стр. 1"/></StatusBar>
  <StackPanel Margin="12" Spacing="8">
    <Expander x:Name="more" Header="Ещё" Expanded="opened"><TextBlock x:Name="inside" Text="Внутри"/></Expander>
    <GroupBox Header="Группа"><CheckBox Content="Флажок"/></GroupBox>
    <UniformGrid Columns="3" Width="300" HorizontalAlignment="Left"><Border x:Name="u1" Height="20"/><Border/><Border/><Border x:Name="u4"/></UniformGrid>
    <Viewbox Width="200" Height="80" HorizontalAlignment="Left"><Button x:Name="big" Content="Крупно" Click="big"/></Viewbox>
  </StackPanel>
</DockPanel>"#,
    );
    let h = &mut p.host;
    assert_eq!(h.warnings(), Vec::<String>::new());
    click(h, "save");
    click(h, "bold");
    assert!(h.element("bold").get("IsChecked").is_on());
    assert!(h.element("right").window_position().x > 500.0 && h.element("left").window_position().x < 20.0);
    assert_eq!(h.element("inside").width(), 0.0);
    click_in(h, "more", 100.0, 20.0);
    assert!(h.element("inside").width() > 0.0);
    let (a, b) = (h.element("u1").window_position(), h.element("u4").window_position());
    assert_eq!((b.x, b.y), (a.x, a.y + 20.0));
    // Кнопка нажимается там, где её видно.
    let big = h.element("big").window_position();
    h.click(big.x + 100.0, big.y + 60.0);
    shot(h, "simple");
    assert_eq!(p.calls(), ["save", "opened", "big"]);
}

#[test]
fn grid_splitter_moves_both_sides() {
    let mut p = show(
        r#"<Grid ColumnDefinitions="200,Auto,*" RowDefinitions="*,6,*">
  <Border x:Name="a"/><GridSplitter x:Name="s" Grid.Column="1"/><Border x:Name="b" Grid.Column="2"/>
  <GridSplitter x:Name="r" Grid.Row="1" Grid.ColumnSpan="3"/><Border x:Name="c" Grid.Row="2"/>
</Grid>"#,
    );
    let h = &mut p.host;
    let drag = |h: &mut Host, name: &str, dx: f32, dy: f32| {
        let e = h.element(name);
        let at = e.window_position();
        let (x, y) = (at.x + e.width() / 2.0, at.y + e.height() / 2.0);
        h.mouse_move(x, y);
        h.mouse_down();
        h.mouse_move(x + dx, y + dy);
        h.mouse_up();
    };
    drag(h, "s", 50.0, 0.0);
    assert_eq!((h.element("a").width(), h.element("b").width()), (250.0, 344.0));
    drag(h, "r", 0.0, -40.0);
    assert!((h.element("a").height() - 167.0).abs() < 1.0 && (h.element("c").height() - 247.0).abs() < 1.0);
    // Дальше края соседа граница не уходит.
    drag(h, "s", -900.0, 0.0);
    assert_eq!(h.element("a").width(), 24.0);
}

#[test]
fn number_box_checks_and_steps() {
    let mut p = show(r#"<StackPanel Margin="20"><NumberBox x:Name="n" Width="160" Minimum="0" Maximum="10" Value="2.5" SmallChange="0.1" ValueChanged="changed"/><Button x:Name="other" Content="Ок"/></StackPanel>"#);
    let h = &mut p.host;
    assert_eq!(h.warnings(), Vec::<String>::new());
    click_in(h, "n", 30.0, 16.0);
    h.key_down(Some(Key::Up), "ArrowUp");
    h.key_down(Some(Key::Up), "ArrowUp");
    assert_eq!(shown(h, "n", "Value"), "2.7");
    h.set_modifiers(CTRL);
    h.key_down(Some(Key::SelectAll), "A");
    h.set_modifiers(Modifiers::default());
    h.text_input("7,25");
    h.key_down(Some(Key::Enter), "Enter");
    assert_eq!(shown(h, "n", "Value"), "7.25");
    h.text_input("999");
    click(h, "other");
    assert_eq!(shown(h, "n", "Value"), "10");
    h.element("n").set("Value", -5.0);
    h.tick(1.0);
    assert_eq!(shown(h, "n", "Value"), "0");
    // Кнопка «вверх» справа.
    click_in(h, "n", 160.0 - 46.0, 16.0);
    assert_eq!(shown(h, "n", "Value"), "0.1");
    shot(h, "number");
}

#[derive(Default, ViewModel)]
struct Trip {
    start: Option<Date>,
    time: String,
    color: String,
    city: String,
    cities: Vec<String>,
}

#[test]
fn dates_times_and_colors_reach_the_model() {
    let model = Trip {
        start: Date::new(2026, 12, 22),
        time: "09:30".into(),
        color: "#0078D4".into(),
        ..Default::default()
    };
    let mut p = show_model(
        r#"<StackPanel Margin="20" Spacing="8">
  <DatePicker x:Name="d" SelectedDate="{Binding Start}" MinDate="2026-12-10" DateChanged="date"/>
  <TimePicker x:Name="t" SelectedTime="{Binding Time}"/>
  <TextBlock x:Name="check" Text="{Binding Start}"/><TextBlock x:Name="time" Text="{Binding Time}"/>
  <ColorPicker x:Name="c" Color="{Binding Color}"/><TextBlock x:Name="color" Text="{Binding Color}"/>
</StackPanel>"#,
        model,
    );
    let h = &mut p.host;
    assert_eq!(h.warnings(), Vec::<String>::new());
    assert!(h.element("d").shown_text().contains("22.12.2026"));
    click(h, "d");
    assert!(h.element("d").shown_text().contains("Декабрь 2026"));
    shot(h, "date");
    // Стрелки ходят по календарю, раньше минимума нельзя.
    h.key_down(Some(Key::Down), "ArrowDown");
    assert_eq!(shown(h, "check", "Text"), "2026-12-29");
    for _ in 0..5 {
        h.key_down(Some(Key::Up), "ArrowUp");
    }
    assert_eq!(shown(h, "check", "Text"), "2026-12-10");
    // Первая строка дней: 30 ноября и далее; понедельник второй строки, 7-е, недоступен, четвёртой — 21-е.
    let at = h.element("d").window_position();
    let day = |h: &mut Host, column: f32, row: f32| {
        // Рамка 2+1, отступ 8, заголовок 32+4, дни по 40×36 со строкой названий.
        h.click(at.x + 9.0 + 40.0 * column + 20.0, at.y + 32.0 + 3.0 + 9.0 + 36.0 + 36.0 * (row + 1.0) + 18.0);
    };
    day(h, 0.0, 1.0);
    assert_eq!(shown(h, "check", "Text"), "2026-12-10");
    day(h, 0.0, 3.0);
    assert_eq!(shown(h, "check", "Text"), "2026-12-21");
    assert!(!h.element("d").get("IsDropDownOpen").is_on());

    click(h, "t");
    shot(h, "time");
    h.key_down(Some(Key::Down), "ArrowDown");
    assert_eq!(shown(h, "time", "Text"), "09:35");
    h.key_down(Some(Key::Escape), "Escape");

    // Правый верхний угол поля — чистый оттенок.
    let c = h.element("c").window_position();
    h.click(c.x + 259.0, c.y + 0.5);
    let color = shown(h, "color", "Text");
    assert!(color.starts_with("#FF") && color.len() == 9, "{color}");
    shot(h, "color");
}

#[test]
fn combo_and_suggestions_accept_text() {
    let model = Trip {
        cities: ["Москва", "Минск", "Самара", "Саратов"].map(String::from).to_vec(),
        ..Default::default()
    };
    let mut p = show_model(
        r#"<StackPanel Margin="20" Spacing="8">
  <ComboBox x:Name="combo" Width="200" IsEditable="True" ItemsSource="{Binding Cities}" Text="{Binding City}"/>
  <AutoSuggestBox x:Name="box" Width="200" ItemsSource="{Binding Cities}" QuerySubmitted="asked"/>
  <TextBlock x:Name="city" Text="{Binding City}"/>
</StackPanel>"#,
        model,
    );
    let h = &mut p.host;
    click_in(h, "combo", 30.0, 16.0);
    h.text_input("Тула");
    assert_eq!((shown(h, "city", "Text"), shown(h, "combo", "SelectedIndex")), ("Тула".into(), "-1".into()));
    h.set_modifiers(CTRL);
    h.key_down(Some(Key::SelectAll), "A");
    h.set_modifiers(Modifiers::default());
    h.text_input("минск");
    assert_eq!(shown(h, "combo", "SelectedIndex"), "1");
    h.key_down(Some(Key::Down), "ArrowDown");
    assert_eq!(shown(h, "city", "Text"), "Самара");

    click_in(h, "box", 30.0, 16.0);
    h.text_input("са");
    assert!(h.element("box").get("IsDropDownOpen").is_on());
    let text = h.element("box").shown_text();
    assert!(text.contains("Самара Саратов") && !text.contains("Москва"), "{text}");
    shot(h, "suggest");
    h.key_down(Some(Key::Down), "ArrowDown");
    h.key_down(Some(Key::Down), "ArrowDown");
    h.key_down(Some(Key::Enter), "Enter");
    assert_eq!((shown(h, "box", "Text"), shown(h, "box", "SelectedIndex")), ("Саратов".into(), "3".into()));
    assert!(!h.element("box").get("IsDropDownOpen").is_on());
    h.text_input("!");
    h.key_down(Some(Key::Enter), "Enter");
    assert_eq!(p.calls(), ["asked", "asked"]);
}

#[test]
fn navigation_shows_pages_and_folds() {
    let mut p = show(
        r#"<NavigationView x:Name="nav" SelectedIndex="0" PaneTitle="Почта" OpenPaneLength="200" PaneDisplayMode="Left">
  <NavigationView.MenuItems>
    <NavigationViewItem Content="Входящие"><NavigationViewItem.Icon><Path Data="M0,0 H14 V10 H0 Z" Stroke="Black"/></NavigationViewItem.Icon>
      <NavigationViewItem.Page><TextBlock x:Name="inbox" Text="Писем нет"/></NavigationViewItem.Page></NavigationViewItem>
    <NavigationViewItem x:Name="sent" Content="Отправленные"/>
  </NavigationView.MenuItems>
  <NavigationView.PaneFooter><NavigationViewItem Content="Параметры"/></NavigationView.PaneFooter>
  <TextBlock Text="Общая страница"/>
</NavigationView>"#,
    );
    let h = &mut p.host;
    assert_eq!(h.warnings(), Vec::<String>::new());
    let text = |h: &Host| h.element("nav").shown_text();
    assert!(text(h).contains("Писем нет") && !text(h).contains("Общая"), "{}", text(h));
    shot(h, "nav");
    click(h, "sent");
    assert!(text(h).contains("Общая страница") && !text(h).contains("Писем нет"));
    let before = h.element("nav").shown_text();
    h.click(24.0, 22.0);
    h.tick(100.0);
    h.tick(101.0);
    assert!(!h.element("nav").get("IsPaneOpen").is_on());
    assert!(before == text(h));
    h.key_down(Some(Key::Escape), "Escape");
    shot(h, "nav-folded");
}

#[test]
fn split_view_and_info_bar() {
    let mut p = show(
        r#"<SplitView x:Name="split" DisplayMode="CompactOverlay" OpenPaneLength="180" IsPaneOpen="False">
  <SplitView.Pane><TextBlock x:Name="pane" Text="Панель"/></SplitView.Pane>
  <StackPanel x:Name="body"><InfoBar x:Name="info" IsOpen="True" Severity="Warning" Title="Внимание" Message="Место на диске кончается" Closed="closed"/></StackPanel>
</SplitView>"#,
    );
    let h = &mut p.host;
    assert_eq!(h.warnings(), Vec::<String>::new());
    assert_eq!(h.element("body").window_position().x, 48.0);
    h.element("split").set("IsPaneOpen", true);
    h.tick(1.0);
    h.tick(2.0);
    assert_eq!(h.element("body").window_position().x, 48.0);
    shot(h, "split");
    // Щелчок мимо панели закрывает её и до полосы не доходит.
    h.click(590.0, 24.0);
    assert!(!h.element("split").get("IsPaneOpen").is_on() && h.element("info").get("IsOpen").is_on());
    h.click(575.0, 24.0);
    assert!(!h.element("info").get("IsOpen").is_on());
    assert_eq!(h.element("info").height(), 0.0);
    assert_eq!(p.calls(), ["closed"]);
}

#[test]
fn dialog_holds_the_window() {
    let mut p = show(
        r#"<Grid><Button x:Name="under" Content="Под диалогом" Click="under" HorizontalAlignment="Center" VerticalAlignment="Center"/>
  <ContentDialog x:Name="ask" Title="Удалить файл?" Content="Вернуть его не получится." PrimaryButtonText="Удалить" CloseButtonText="Отмена"
                 PrimaryButtonClick="yes" CloseButtonClick="no" Opened="opened" Closed="closed"/></Grid>"#,
    );
    let h = &mut p.host;
    let ask = rustxaml::ContentDialog::from(h.element("ask"));
    ask.show();
    h.tick(1.0);
    assert_eq!(h.warnings(), Vec::<String>::new());
    shot(h, "dialog");
    click(h, "under");
    h.focus_lost();
    assert!(ask.is_open());
    h.key_down(Some(Key::Escape), "Escape");
    assert!(!ask.is_open());
    ask.show();
    h.tick(3.0);
    // Фокус сразу внутри: Tab ходит по двум кнопкам и наружу не выходит.
    for _ in 0..3 {
        h.key_down(Some(Key::Tab), "Tab");
        assert!(!h.element("under").is_focused());
    }
    h.key_down(Some(Key::Tab), "Tab");
    h.key_down(Some(Key::Enter), "Enter");
    assert!(!ask.is_open());
    click(h, "under");
    assert_eq!(p.calls(), ["opened", "no", "closed", "opened", "yes", "closed", "under"]);
}

#[test]
fn several_rows_are_selected() {
    let rows: String = (0..6).map(|i| format!("<x:String>строка {i}</x:String>")).collect();
    let mut p = show(&format!(
        r#"<StackPanel><ListBox x:Name="a" SelectionMode="Extended" SelectionChanged="changed">{rows}</ListBox></StackPanel>"#
    ));
    let h = &mut p.host;
    let list = rustxaml::Selector::from(h.element("a"));
    let row = |h: &mut Host, n: f32| h.click(50.0, 2.0 + 40.0 * n + 20.0);
    row(h, 1.0);
    h.set_modifiers(CTRL);
    row(h, 4.0);
    assert_eq!(list.selected_indices(), [1, 4]);
    row(h, 1.0);
    assert_eq!((list.selected_indices(), list.selected_index()), (vec![4], Some(4)));
    h.set_modifiers(SHIFT);
    row(h, 2.0);
    assert_eq!(list.selected_indices(), [1, 2]);
    shot(h, "many");
    h.set_modifiers(Modifiers::default());
    row(h, 3.0);
    h.set_modifiers(SHIFT);
    h.key_down(Some(Key::Down), "ArrowDown");
    assert_eq!(list.selected_indices(), [3, 4]);
    h.set_modifiers(CTRL);
    h.key_down(Some(Key::SelectAll), "A");
    assert_eq!(list.selected_indices().len(), 6);
    list.set_selected_index(Some(0));
    h.tick(1.0);
    assert_eq!(list.selected_indices(), [0]);
}

#[derive(Default, ViewModel)]
struct Row {
    a: String,
    b: String,
    c: String,
}

#[derive(Default, ViewModel)]
struct Rows {
    rows: Vec<Row>,
}

#[test]
fn table_columns_move_and_stay() {
    let rows = (0..4).map(|i| Row { a: format!("а{i}"), b: format!("б{i}"), c: format!("в{i}") }).collect();
    let mut p = show_model(
        r#"<DataGrid x:Name="g" ItemsSource="{Binding Rows}" SelectionMode="Extended" FrozenColumnCount="1" ColumnReordered="moved">
  <DataGridTextColumn Header="А" Binding="{Binding A}" Width="200"/><DataGridTextColumn Header="Б" Binding="{Binding B}" Width="300"/><DataGridTextColumn Header="В" Binding="{Binding C}" Width="400"/>
</DataGrid>"#,
        Rows { rows },
    );
    let h = &mut p.host;
    // Прокрутка вбок: первый столбец на месте, под ним ничего не нажимается.
    h.set_modifiers(SHIFT);
    h.mouse_move(300.0, 100.0);
    h.wheel(-10.0);
    h.set_modifiers(Modifiers::default());
    h.tick(1.0);
    shot(h, "frozen");
    h.click(100.0, 50.0);
    h.click(100.0, 50.0);
    h.text_input("новое");
    h.key_down(Some(Key::Enter), "Enter");
    assert!(h.element("g").shown_text().contains("новое") && !h.element("g").shown_text().contains("а0"));
    h.set_modifiers(SHIFT);
    h.wheel(100.0);
    h.set_modifiers(Modifiers::default());
    // Третий столбец — вперёд второго.
    h.mouse_move(600.0 - 40.0, 18.0);
    h.mouse_down();
    h.mouse_move(400.0, 18.0);
    h.mouse_move(260.0, 18.0);
    shot(h, "reorder");
    h.mouse_up();
    assert!(h.element("g").shown_text().contains("А В Б"), "{}", h.element("g").shown_text());
    // Правка идёт в то же поле, что и раньше.
    h.click(300.0, 50.0);
    h.click(300.0, 50.0);
    h.text_input("третье");
    h.key_down(Some(Key::Enter), "Enter");
    let text = h.element("g").shown_text();
    assert!(text.contains("третье") && !text.contains("в0") && text.contains("б0"), "{text}");
    let grid = rustxaml::DataGrid::from(h.element("g"));
    h.click(300.0, 50.0);
    h.set_modifiers(SHIFT);
    h.click(300.0, 120.0);
    assert_eq!(grid.selected_indices(), [0, 1, 2]);
    assert_eq!(p.calls(), ["moved"]);
}

#[derive(Default, ViewModel)]
struct Note {
    name: String,
    body: String,
}

#[test]
fn text_is_made_of_parts() {
    let mut p = show_model(
        r##"<StackPanel Margin="20" Spacing="10">
  <TextBlock x:Name="t" FontSize="16" TextWrapping="Wrap">Привет, <Bold>{}</Bold><Bold><Run Text="{Binding Name}"/></Bold>! Есть
    <Run Foreground="#C00000" FontSize="26">крупно</Run>, <Italic>курсив и <Underline>черта</Underline></Italic>
    и <Hyperlink x:Name="link" Click="open">ссылка</Hyperlink>.<LineBreak/>Новая строка.</TextBlock>
  <TextBlock x:Name="plain" Text="Обычный"/>
</StackPanel>"##
            .replace("<Bold>{}</Bold>", "")
            .as_str(),
        Note { name: "Анна".into(), ..Default::default() },
    );
    let h = &mut p.host;
    assert_eq!(h.warnings(), Vec::<String>::new());
    assert_eq!(h.element("t").shown_text(), "Привет, Анна! Есть крупно, курсив и черта и ссылка.\nНовая строка.");
    assert!(h.element("t").height() > 50.0);
    shot(h, "inlines");
    // Ссылка нажимается только на своих буквах.
    let at = h.element("t").window_position();
    let mut hits = Vec::new();
    for x in (0..560).step_by(6) {
        h.mouse_move(at.x + x as f32, at.y + 24.0);
        if h.element("link").get("IsPointerOver").is_on() {
            hits.push(x);
        }
    }
    assert!(hits.len() > 4 && hits.len() < 20, "{hits:?}");
    h.click(at.x + hits[2] as f32, at.y + 24.0);
    h.click(at.x + 5.0, at.y + 24.0);
    assert_eq!(p.calls(), ["open"]);
}

#[test]
fn rich_text_box_formats_and_undoes() {
    let mut p = show_model(
        r#"<StackPanel Margin="20" Spacing="10"><RichTextBox x:Name="r" Document="{Binding Body}" Height="120"/><TextBlock x:Name="raw" Text="{Binding Body}"/></StackPanel>"#,
        Note { body: "один <b>два</b> три".into(), ..Default::default() },
    );
    let h = &mut p.host;
    let field = rustxaml::RichTextBox::from(h.element("r"));
    assert_eq!(field.text(), "один два три");
    let raw = |h: &Host| h.element("raw").get("Text").shown();
    click_in(h, "r", 300.0, 20.0);
    // Набранное после жирного слова — обычное, внутри него — жирное.
    h.text_input("!");
    assert_eq!(raw(h), "один <b>два</b> три!");
    h.key_down(Some(Key::Home), "Home");
    h.set_modifiers(SHIFT);
    for _ in 0..4 {
        h.key_down(Some(Key::Right), "ArrowRight");
    }
    h.set_modifiers(CTRL);
    h.key_down(None, "I");
    assert_eq!(raw(h), "<i>один</i> <b>два</b> три!");
    assert!(field.selection_format().italic);
    field.format(|f| (f.size, f.color) = (Some(24.0), Some(0xffc0_0000)));
    h.tick(1.0);
    assert_eq!(raw(h), "<i><font size=24 color=#C00000>один</font></i> <b>два</b> три!");
    shot(h, "rich");
    h.key_down(None, "Z");
    h.key_down(None, "Z");
    assert_eq!(raw(h), "один <b>два</b> три!");
    h.key_down(None, "Y");
    assert_eq!(raw(h), "<i>один</i> <b>два</b> три!");
    // Без выделения Ctrl+U действует на следующий текст.
    h.key_down(Some(Key::End), "End");
    h.key_down(None, "U");
    h.set_modifiers(Modifiers::default());
    h.text_input("да");
    h.key_down(Some(Key::Enter), "Enter");
    assert!(raw(h).ends_with("три!<u>да\n</u>"), "{}", raw(h));
    field.set_document("<s>заново</s>");
    h.tick(2.0);
    assert_eq!((field.text(), raw(h)), ("заново".into(), "<s>заново</s>".into()));
}
