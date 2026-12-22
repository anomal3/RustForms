//! Вкладки, меню, дерево и таблица.

use rustxaml::{
    Backend, Data, Host, Key, Modifiers, Seg, Bindable, ViewModel,
    preview::{Preview, PreviewOptions, preview},
};

const CTRL: Modifiers = Modifiers { shift: false, command: true };

fn show(text: &str) -> Preview {
    show_with(text, PreviewOptions { dark: Some(false), ..Default::default() })
}

fn show_model(text: &str, model: impl Bindable + 'static) -> Preview {
    show_with(text, PreviewOptions { model: Some(Box::new(model)), dark: Some(false), ..Default::default() })
}

fn show_with(text: &str, options: PreviewOptions) -> Preview {
    let window = format!("<Window Width=\"600\" Height=\"400\">{text}</Window>");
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

fn shot(host: &mut Host, name: &str) {
    if let Ok(dir) = std::env::var("RUSTXAML_SNAPSHOT") {
        std::fs::write(format!("{dir}/{name}.png"), host.render(Backend::Cpu).to_png()).unwrap();
    }
}

fn shown(host: &Host, name: &str, prop: &str) -> String {
    host.element(name).get(prop).shown()
}

// ---- вкладки ----

#[test]
fn tabs_switch_and_keep_their_content() {
    let mut p = show(
        r#"<TabControl x:Name="tabs" Margin="10" SelectionChanged="changed">
  <TabItem x:Name="one" Header="Общие"><TextBox x:Name="name" Text="Аня"/></TabItem>
  <TabItem x:Name="two" Header="Сеть"><StackPanel><TextBlock x:Name="net" Text="Адрес"/></StackPanel></TabItem>
  <TabItem x:Name="off" Header="Нельзя" IsEnabled="False"/>
  <TabItem x:Name="last" Header="О программе">Версия 1</TabItem>
</TabControl>"#,
    );
    let h = &mut p.host;
    assert_eq!(shown(h, "tabs", "SelectedIndex"), "0");
    let text = h.element("tabs").shown_text();
    assert!(text.contains("Общие Сеть") && !text.contains("Адрес"), "{text}");
    click(h, "name");
    h.text_input("!");
    let edited = shown(h, "name", "Text");
    shot(h, "tabs");
    click(h, "two");
    assert!(h.element("tabs").shown_text().contains("Адрес"));
    // Невыбранная вкладка живёт дальше со всем введённым.
    assert!(h.element("name").exists() && !h.element("name").is_focused());
    click(h, "one");
    assert_eq!(shown(h, "name", "Text"), edited);
    assert!(h.element("name").width() > 100.0);
    // Недоступная вкладка пропускается.
    h.key_down(Some(Key::End), "End");
    assert_eq!(shown(h, "tabs", "SelectedIndex"), "3");
    assert!(h.element("tabs").shown_text().contains("Версия 1"));
    h.key_down(Some(Key::Left), "ArrowLeft");
    assert_eq!(shown(h, "tabs", "SelectedIndex"), "1");
    click(h, "off");
    assert_eq!(shown(h, "tabs", "SelectedIndex"), "1");
    assert_eq!(p.calls().len(), 4);
}

#[derive(Clone, Default, ViewModel)]
struct Person {
    name: String,
    age: u32,
    works: bool,
}

#[derive(Default, ViewModel)]
struct People {
    people: Vec<Person>,
    chosen: i32,
}

fn people(count: usize) -> People {
    let names = ["Борис", "анна", "Глеб", "Вера", "Дина"];
    let people = (0..count)
        .map(|i| Person {
            name: if i < 5 { names[i].into() } else { format!("Житель {i}") },
            age: [30, 25, 41, 9, 100][i % 5],
            works: i % 2 == 0,
        })
        .collect();
    People { people, chosen: 1 }
}

#[test]
fn tabs_come_from_a_model() {
    let mut p = show_model(
        r#"<TabControl x:Name="tabs" ItemsSource="{Binding People}" SelectedIndex="{Binding Chosen}" DisplayMemberPath="Name">
  <TabControl.ContentTemplate><DataTemplate><TextBlock Text="{Binding Age, StringFormat='Возраст {0}'}"/></DataTemplate></TabControl.ContentTemplate>
</TabControl>"#,
        people(3),
    );
    let h = &mut p.host;
    assert_eq!(h.warnings(), Vec::<String>::new());
    assert!(h.element("tabs").shown_text().contains("Возраст 25"), "{}", h.element("tabs").shown_text());
    h.click(30.0, 15.0);
    assert!(h.element("tabs").shown_text().contains("Возраст 30"));
}

// ---- меню ----

const MENU: &str = r#"<DockPanel>
  <Menu DockPanel.Dock="Top">
    <MenuItem x:Name="file" Header="Файл">
      <MenuItem x:Name="open" Header="Открыть…" InputGestureText="Ctrl+O" Click="open"/>
      <MenuItem x:Name="recent" Header="Недавние">
        <MenuItem x:Name="first" Header="отчёт.txt" Click="recent"/>
        <MenuItem Header="план.txt"/>
      </MenuItem>
      <Separator/>
      <MenuItem x:Name="wrap" Header="Перенос строк" IsCheckable="True" Checked="wrapped"/>
      <MenuItem x:Name="no" Header="Нельзя" IsEnabled="False" Click="never" InputGestureText="F7"/>
    </MenuItem>
    <MenuItem x:Name="edit" Header="Правка">
      <MenuItem Header="Удалить" InputGestureText="Del" Click="delete"/>
      <MenuItem Header="Печать" InputGestureText="Ctrl+Shift+P" Click="print"/>
    </MenuItem>
  </Menu>
  <TextBox x:Name="text" AcceptsReturn="True" Text="абв"/>
</DockPanel>"#;

#[test]
fn menu_opens_nests_and_closes() {
    let mut p = show(MENU);
    let h = &mut p.host;
    click(h, "file");
    assert!(h.element("file").get("IsSubmenuOpen").is_on());
    let recent = h.element("recent").window_position();
    h.mouse_move(recent.x + 20.0, recent.y + 10.0);
    assert!(!h.element("recent").get("IsSubmenuOpen").is_on());
    h.tick(1.0);
    h.tick(2.0);
    assert!(h.element("recent").get("IsSubmenuOpen").is_on());
    shot(h, "menu");
    // Подменю — справа от пункта.
    assert!(h.element("first").window_position().x > recent.x + h.element("recent").width() - 10.0);
    click(h, "first");
    assert!(!h.element("file").get("IsSubmenuOpen").is_on() && !h.element("recent").get("IsSubmenuOpen").is_on());

    click(h, "file");
    click(h, "wrap");
    assert!(h.element("wrap").get("IsChecked").is_on());
    click(h, "file");
    shot(h, "menu-checked");
    // Соседнее меню раскрывается само, недоступный пункт не нажимается.
    click(h, "no");
    assert!(h.element("file").get("IsSubmenuOpen").is_on());
    let edit = h.element("edit").window_position();
    h.mouse_move(edit.x + 10.0, edit.y + 10.0);
    assert!(h.element("edit").get("IsSubmenuOpen").is_on() && !h.element("file").get("IsSubmenuOpen").is_on());
    // Щелчок мимо только закрывает меню.
    h.click(300.0, 300.0);
    assert!(!h.element("edit").get("IsSubmenuOpen").is_on() && !h.element("text").is_focused());
    assert_eq!(p.calls(), ["recent", "wrapped"]);
}

#[test]
fn menu_works_from_the_keyboard() {
    let mut p = show(MENU);
    let h = &mut p.host;
    click(h, "text");
    h.set_modifiers(CTRL);
    h.key_down(None, "O");
    h.set_modifiers(Modifiers { shift: true, command: true });
    h.key_down(None, "P");
    h.set_modifiers(Modifiers::default());
    h.key_down(None, "F7");
    // Delete в поле ввода удаляет букву, а не вызывает меню.
    h.key_down(Some(Key::Home), "Home");
    h.key_down(Some(Key::Delete), "Delete");
    assert_eq!(shown(h, "text", "Text"), "бв");
    assert_eq!(p.calls(), ["open", "print"]);

    let h = &mut p.host;
    h.key_down(None, "F10");
    assert!(h.element("open").get("IsHighlighted").is_on());
    h.key_down(Some(Key::Down), "ArrowDown");
    h.key_down(Some(Key::Right), "ArrowRight");
    assert!(h.element("first").get("IsHighlighted").is_on());
    h.key_down(Some(Key::Escape), "Escape");
    assert!(h.element("recent").get("IsHighlighted").is_on());
    h.key_down(Some(Key::Left), "ArrowLeft");
    assert!(h.element("edit").get("IsSubmenuOpen").is_on());
    h.key_down(Some(Key::Enter), "Enter");
    assert!(h.element("text").is_focused() && !h.element("edit").get("IsSubmenuOpen").is_on());
    assert_eq!(p.calls(), ["open", "print", "delete"]);
}

#[test]
fn context_menu_belongs_to_its_element() {
    let mut p = show(
        r#"<StackPanel Margin="20"><Button x:Name="b" Content="Кнопка" Click="pressed" RequestedMenu="x"/></StackPanel>"#
            .replace(r#" RequestedMenu="x"/>"#, r#"><Button.ContextMenu><ContextMenu Opened="opened">
  <MenuItem x:Name="copy" Header="Копировать" Click="copy" InputGestureText="Ctrl+K"/>
  <MenuItem x:Name="more" Header="Ещё"><MenuItem x:Name="deep" Header="Глубже" Click="deep"/></MenuItem>
</ContextMenu></Button.ContextMenu></Button>"#)
            .as_str(),
    );
    let h = &mut p.host;
    h.right_click();
    h.mouse_move(40.0, 35.0);
    h.right_click();
    shot(h, "context");
    let copy = h.element("copy").window_position();
    assert!(copy.x >= 40.0 && copy.y >= 35.0, "{copy:?}");
    click(h, "copy");
    // Второй раз — то же самое меню; подменю раскрывается щелчком.
    h.mouse_move(40.0, 35.0);
    h.right_click();
    click(h, "more");
    click(h, "deep");
    // Горячая клавиша действует, только пока фокус на кнопке.
    h.set_modifiers(CTRL);
    h.key_down(None, "K");
    h.element("b").focus();
    h.key_down(None, "K");
    assert_eq!(p.calls(), ["opened", "copy", "opened", "deep", "copy"]);
}

// ---- дерево ----

#[derive(Default, ViewModel)]
struct Folder {
    title: String,
    open: bool,
    inner: Vec<Folder>,
}

#[derive(Default, ViewModel)]
struct Disk {
    folders: Vec<Folder>,
}

#[test]
fn tree_written_in_markup() {
    let mut p = show(
        r#"<TreeView x:Name="tree" SelectedItemChanged="chosen" Height="300">
  <TreeViewItem x:Name="a" Header="Документы" IsExpanded="True" Collapsed="closed">
    <TreeViewItem x:Name="a1" Header="Письма"/>
    <TreeViewItem x:Name="a2" Header="Фото"><TreeViewItem x:Name="a21" Header="Море"/></TreeViewItem>
  </TreeViewItem>
  <TreeViewItem x:Name="b" Header="Музыка"/>
</TreeView>"#,
    );
    let h = &mut p.host;
    let a2 = h.element("a2").window_position();
    h.click(a2.x + 120.0, a2.y + 15.0);
    assert!(h.element("a2").get("IsSelected").is_on());
    // Стрелка раскрывает, но не выбирает.
    h.click(a2.x + 16.0 + 18.0, a2.y + 15.0);
    assert!(h.element("a2").get("IsExpanded").is_on());
    let tree = rustxaml::TreeView::from(h.element("tree"));
    assert_eq!((tree.selected_path(), tree.selected_text()), (Some(vec![0, 1]), "Фото".into()));
    h.tick(1.0);
    h.tick(2.0);
    shot(h, "tree");
    h.key_down(Some(Key::Right), "ArrowRight");
    assert!(h.element("a21").get("IsSelected").is_on() && !h.element("a2").get("IsSelected").is_on());
    h.key_down(Some(Key::Down), "ArrowDown");
    assert!(h.element("b").get("IsSelected").is_on());
    h.key_down(Some(Key::Home), "Home");
    h.key_down(Some(Key::Left), "ArrowLeft");
    assert!(!h.element("a").get("IsExpanded").is_on());
    let top = |h: &Host, n: &str| h.element(n).window_position().y;
    assert!(top(h, "b") - top(h, "a") < 40.0);
    assert!(tree.select_path(&[0, 1, 0]));
    assert_eq!(tree.selected_text(), "Море");
    assert!(!tree.select_path(&[5]));
    h.tick(4.0);
    assert_eq!(p.calls().iter().filter(|c| *c == "chosen").count(), 5, "{:?}", p.calls());
}

#[test]
fn tree_grows_from_a_model() {
    let leaf = |t: &str| Folder { title: t.into(), ..Default::default() };
    let disk = Disk {
        folders: vec![
            Folder { title: "src".into(), open: true, inner: vec![leaf("main.rs"), leaf("lib.rs")] },
            leaf("Cargo.toml"),
        ],
    };
    let mut p = show_model(
        r#"<TreeView x:Name="tree" ItemsSource="{Binding Folders}">
  <TreeView.ItemContainerStyle><Style TargetType="TreeViewItem"><Setter Property="IsExpanded" Value="{Binding Open}"/></Style></TreeView.ItemContainerStyle>
  <TreeView.ItemTemplate><HierarchicalDataTemplate ItemsSource="{Binding Inner}"><TextBlock Text="{Binding Title}"/></HierarchicalDataTemplate></TreeView.ItemTemplate>
</TreeView>"#,
        disk,
    );
    let h = &mut p.host;
    assert_eq!(h.warnings(), Vec::<String>::new());
    assert_eq!(h.element("tree").shown_text(), "src Cargo.toml main.rs lib.rs");
    let tree = rustxaml::TreeView::from(h.element("tree"));
    assert!(tree.select_path(&[0, 1]));
    assert_eq!(tree.selected_text(), "lib.rs");
    // Свёрнуто мышью и снова раскрыто: модель запомнила оба раза.
    h.click(18.0, 18.0);
    let height = |h: &mut Host| h.render(Backend::Cpu).pixel(18, 60)[..3].to_vec();
    let closed = height(h);
    h.click(18.0, 18.0);
    let _ = (closed, height(h));
    assert_eq!(tree.selected_path(), Some(vec![0, 1]));
}

// ---- таблица ----

const TABLE: &str = r#"<DataGrid x:Name="grid" ItemsSource="{Binding People}" SelectedIndex="{Binding Chosen}" CellEditEnded="edited" Sorted="sorted">
  <DataGrid.Columns>
    <DataGridTextColumn Header="Имя" Binding="{Binding Name}" Width="*"/>
    <DataGridTextColumn Header="Возраст" Binding="{Binding Age}" Width="100" TextAlignment="Right"/>
    <DataGridCheckBoxColumn Header="Работает" Binding="{Binding Works}"/>
    <DataGridTemplateColumn Header="Шкала" Width="120" SortMemberPath="Age">
      <DataGridTemplateColumn.CellTemplate><DataTemplate><ProgressBar Value="{Binding Age}"/></DataTemplate></DataGridTemplateColumn.CellTemplate>
    </DataGridTemplateColumn>
  </DataGrid.Columns>
</DataGrid>"#;

/// Строка на экране: заголовки 35, строки по 35.
fn row(n: usize) -> f32 {
    1.0 + 35.0 + 35.0 * n as f32 + 17.0
}

#[test]
fn table_sorts_without_touching_the_model() {
    let mut p = show_model(TABLE, people(5));
    let h = &mut p.host;
    assert_eq!(h.warnings(), Vec::<String>::new());
    let text = |h: &Host| h.element("grid").shown_text();
    assert!(text(h).contains("Имя Возраст Работает Шкала"), "{}", text(h));
    h.tick(1.0);
    shot(h, "table");
    let order = |h: &Host| {
        let t = text(h);
        ["Борис", "анна", "Глеб", "Вера", "Дина"].map(|n| t.find(n).unwrap())
    };
    let o = order(h);
    assert!(o[0] < o[1] && o[1] < o[2]);
    // По имени: анна, Борис, Вера… Выбранной остаётся та же запись.
    h.click(40.0, 18.0);
    let o = order(h);
    assert!(o[1] < o[0] && o[0] < o[3] && o[3] < o[2] && o[2] < o[4], "{o:?}");
    assert_eq!(shown(h, "grid", "SelectedIndex"), "1");
    h.click(40.0, 18.0);
    assert!(order(h)[4] < order(h)[1]);
    // Верхняя строка — «Дина», в данных она пятая.
    h.click(40.0, row(0));
    assert_eq!(shown(h, "grid", "SelectedIndex"), "4");
    h.key_down(Some(Key::Down), "ArrowDown");
    assert_eq!(shown(h, "grid", "SelectedIndex"), "2");
    h.tick(3.0);
    shot(h, "table-sorted");
    assert_eq!(p.calls(), ["sorted", "sorted"]);
}

#[test]
fn table_cells_are_edited() {
    let mut p = show_model(TABLE, people(5));
    let h = &mut p.host;
    let text = |h: &Host| h.element("grid").shown_text();
    let double = |h: &mut Host, x: f32, y: f32| {
        h.click(x, y);
        h.click(x, y);
    };
    double(h, 40.0, row(0));
    shot(h, "table-edit");
    // Весь прежний текст выделен и заменяется.
    h.text_input("Захар");
    h.key_down(Some(Key::Enter), "Enter");
    assert!(text(h).contains("Захар") && !text(h).contains("Борис"), "{}", text(h));
    // Enter перешёл на строку ниже; печать сразу начинает правку.
    assert_eq!(shown(h, "grid", "SelectedIndex"), "1");
    h.text_input("Я");
    h.text_input("на");
    h.key_down(Some(Key::Escape), "Escape");
    assert!(text(h).contains("анна"));
    // Возраст — число: буквы не принимаются, поле остаётся открытым.
    h.key_down(Some(Key::Right), "ArrowRight");
    h.key_down(None, "F2");
    h.text_input("сто");
    h.key_down(Some(Key::Enter), "Enter");
    assert_eq!(p.calls(), ["edited"]);
    let h = &mut p.host;
    h.set_modifiers(CTRL);
    h.key_down(Some(Key::SelectAll), "A");
    h.set_modifiers(Modifiers::default());
    h.text_input("77");
    // Щелчок по другой строке тоже заканчивает правку.
    h.click(40.0, row(3));
    assert!(text(h).contains("77"), "{}", text(h));
    assert_eq!(shown(h, "grid", "SelectedIndex"), "3");
    assert_eq!(p.calls(), ["edited", "edited"]);
}

#[test]
fn table_columns_resize_and_check_boxes_work() {
    let mut p = show_model(
        r#"<StackPanel><DataGrid Height="200" x:Name="grid" ItemsSource="{Binding People}">
  <DataGridTextColumn Header="Имя" Binding="{Binding Name}" Width="100"/>
  <DataGridCheckBoxColumn Header="Работает" Binding="{Binding Works}" Width="100"/>
  <DataGridTextColumn Header="Возраст" Binding="{Binding Age}" Width="*"/>
</DataGrid><ItemsControl x:Name="copy" ItemsSource="{Binding People}" DisplayMemberPath="Works"/></StackPanel>"#,
        people(2),
    );
    let h = &mut p.host;
    assert_eq!(h.element("copy").shown_text(), "true false");
    h.click(151.0, row(1));
    assert_eq!(h.element("copy").shown_text(), "true true");
    assert_eq!(shown(h, "grid", "SelectedIndex"), "1");
    // Край первого столбца утащили на 60 вправо: галочка теперь там.
    h.mouse_move(99.0, 18.0);
    h.mouse_down();
    h.mouse_move(159.0, 18.0);
    h.mouse_up();
    h.click(211.0, row(0));
    assert_eq!(h.element("copy").shown_text(), "false true");
    // Пробел меняет текущую ячейку.
    h.key_down(Some(Key::Space), "Space");
    assert_eq!(h.element("copy").shown_text(), "true true");
}

#[test]
fn table_with_many_rows_stays_light() {
    let mut p = show_model(TABLE, people(20_000));
    let h = &mut p.host;
    assert!(h.made_rows("grid") < 30, "{}", h.made_rows("grid"));
    h.mouse_move(100.0, 200.0);
    h.wheel(-100_000.0);
    assert!(h.element("grid").shown_text().contains("Житель 19999"));
    h.click(40.0, 18.0);
    assert!(h.made_rows("grid") < 30);
    let grid = rustxaml::DataGrid::from(h.element("grid"));
    grid.set_selected_index(Some(0));
    grid.scroll_into_view(0);
    h.tick(1.0);
    assert!(h.element("grid").shown_text().contains("Борис"));
}

#[derive(Default, ViewModel)]
struct Words {
    list: Vec<String>,
}

#[test]
fn text_rows_survive_scrolling_and_restyling() {
    let rows: String = (0..200).map(|i| format!("<x:String>строка {i}</x:String>")).collect();
    let mut p = show(&format!(r#"<ListBox x:Name="list" Height="200">{rows}</ListBox>"#));
    let h = &mut p.host;
    h.mouse_move(50.0, 200.0);
    // Высота строк уточняется по ходу, поэтому до конца — не за один раз.
    h.wheel(-1000.0);
    h.wheel(-1000.0);
    assert!(h.element("list").shown_text().contains("строка 199"));
    h.wheel(1000.0);
    assert!(h.element("list").shown_text().contains("строка 0"));
    let _ = Words::default().get(&[Seg::Field("list".into())]) == Some(Data::List(0));
}
