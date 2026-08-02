//! Превью одного товара: окно Bevy, в котором объект показан сам по себе —
//! как карточка в каталоге, а не как участник сцены сортировки.
//!
//! Отличия от демо ([`examples/demo.rs`](../../examples/demo.rs)), где
//! товары падают на пол и ими управляет пользователь:
//!
//! - объект ровно один, и он в центре кадра;
//! - камера не фиксированная, а подобрана под габариты именно этого товара
//!   ([`Tovar::bounding_radius`]) — и мелкий конверт, и стол занимают кадр
//!   одинаково;
//! - физики нет: товар висит в центре и медленно поворачивается вокруг
//!   вертикали, показывая все грани и штрих-код. Ронять его на пол
//!   бессмысленно — превью должно показать товар, а не его падение;
//! - подпись с характеристиками (масса, габариты, состояние штрих-кода).
//!
//! Точка входа — [`Tovar::preview`]; здесь только внутренняя кухня.

use bevy::camera::visibility::RenderLayers;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;

use crate::tovar::{Face, Tovar, FACE_TURN_ANGLE};

/// Цвет фона превью; он же — цвет тумана вдали, чтобы край подиума
/// растворялся в фоне, а не обрывался кромкой. Тот же, что в демо.
pub const PREVIEW_BACKDROP: Color = Color::srgb(0.09, 0.10, 0.13);

/// Скорость вращения превью по умолчанию, рад/с: примерно один оборот за
/// 12 секунд — достаточно медленно, чтобы разглядеть наклейку.
pub const PREVIEW_TURN_SPEED: f32 = 0.52;

/// Настройки превью.
#[derive(Clone, Debug)]
pub struct PreviewOptions {
    /// Заголовок окна. `None` — имя вида товара ([`Tovar::name`]).
    pub title: Option<String>,
    /// Угловая скорость вращения вокруг вертикали, рад/с. `0.0` —
    /// неподвижный товар.
    pub turn_speed: f32,
    /// Показывать подпись с характеристиками.
    pub show_caption: bool,
    /// Цвет фона.
    pub backdrop: Color,
    /// Угол кадра для встроенного превью ([`spawn_preview_overlay`]).
    /// Отдельному окну ([`Tovar::preview`]) не нужен.
    pub corner: PreviewCorner,
    /// Отступ от края кадра, доля высоты. Увеличьте, чтобы разойтись с
    /// собственными панелями приложения.
    pub margin: f32,
    /// Доиграть поворот на одну грань ([`FACE_TURN_ANGLE`]) за указанное
    /// время в секундах, начав с положения «на грань назад».
    ///
    /// Нужно, когда превью показывает не товар вообще, а конкретное событие —
    /// переворот для повторного сканирования. Товар, довёрнутый до конечной
    /// позы ещё при спавне, показывает результат, но не сам переворот: на
    /// экране он просто стоит уже перевёрнутым. `None` — обычная витрина.
    pub face_turn_secs: Option<f32>,
}

impl Default for PreviewOptions {
    fn default() -> Self {
        Self {
            title: None,
            turn_speed: PREVIEW_TURN_SPEED,
            show_caption: true,
            backdrop: PREVIEW_BACKDROP,
            corner: PreviewCorner::default(),
            margin: 0.015,
            face_turn_secs: None,
        }
    }
}

/// Товар, показываемый в превью: помечает сущность, которую вращает
/// [`turntable`].
#[derive(Component)]
struct PreviewSubject {
    turn_speed: f32,
}

/// Данные, которые системе `setup` нужны от товара. Сам товар в ресурс не
/// кладётся: он `Sized + Send + Sync`, но не `Clone`, а `setup` должен
/// забрать его по значению — поэтому едет в `Option` внутри ресурса, откуда
/// его вынимают ровно один раз.
#[derive(Resource)]
struct PreviewSubjectSlot<T>(Option<T>);

/// Ресурс с настройками превью.
#[derive(Resource)]
struct PreviewConfig(PreviewOptions);

/// Собирает и запускает приложение превью. Блокирует поток до закрытия окна.
pub fn run_preview<T: Tovar + Send + Sync + 'static>(tovar: T, options: PreviewOptions) {
    let title = options
        .title
        .clone()
        .unwrap_or_else(|| format!("libobj — {}", tovar.name()));
    let backdrop = options.backdrop;

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title,
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(backdrop))
        // Та же холодная подсветка теней, что в демо: без неё затенённые
        // грани проваливаются в чёрное и форма товара читается хуже.
        .insert_resource(AmbientLight {
            color: Color::srgb(0.72, 0.78, 0.90),
            brightness: 220.0,
            ..default()
        })
        .insert_resource(PreviewSubjectSlot(Some(tovar)))
        .insert_resource(PreviewConfig(options))
        .add_systems(Startup, setup::<T>)
        .add_systems(Update, (turntable, play_face_turn))
        .run();
}

/// Во сколько раз камера отодвигается дальше габаритного радиуса товара.
/// Подобрано так, чтобы вокруг объекта оставались поля и он не упирался в
/// края кадра при повороте самой длинной диагональю к камере.
const CAMERA_DISTANCE_FACTOR: f32 = 3.1;

/// Наклон камеры над горизонтом: три четверти сверху — видно и бок, и верх,
/// то есть большинство мест, куда может быть наклеен штрих-код.
const CAMERA_ELEVATION_FACTOR: f32 = 0.55;

fn setup<T: Tovar + Send + Sync + 'static>(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut fonts: ResMut<Assets<Font>>,
    mut slot: ResMut<PreviewSubjectSlot<T>>,
    config: Res<PreviewConfig>,
) {
    let tovar = slot
        .0
        .take()
        .expect("товар для превью кладётся в слот при запуске и берётся один раз");
    let options = &config.0;

    // Всё, что нужно для сцены и подписи, снимается с товара до того, как он
    // уедет в сущность: дальше он будет уже недоступен по значению.
    let radius = tovar.bounding_radius();
    let caption = describe(&tovar);

    // Поза покоя: товар показывается лежащим так, как он лёг бы на складе,
    // а не в «сыром» виде локальных координат. Конверт, например, задан как
    // призма с толщиной по локальной Z — без разворота он стоял бы в кадре
    // тонкой пластиной на ребре (в демо тот же разворот делается руками при
    // спавне).
    let rest = resting_rotation(&tovar);

    // Габариты уже в позе покоя: опорная функция спрашивается по
    // направлениям, переведённым в локальные координаты обратным поворотом.
    let extent = |dir: Vec3| (rest * tovar.support(rest.inverse() * dir)).dot(dir);
    let height = extent(Vec3::Y) + extent(Vec3::NEG_Y);
    let width = (extent(Vec3::X) + extent(Vec3::NEG_X)).max(extent(Vec3::Z) + extent(Vec3::NEG_Z));

    // Камера: расстояние — от того размера, который в кадре критичнее.
    // Считать его по габаритному радиусу нельзя: у плоского конверта радиус
    // задаёт диагональ, и товар выходил бы крошечным, а у высокого цилиндра,
    // наоборот, упирался бы в верх кадра. Поэтому берётся максимум ширины и
    // высоты — с поправкой на то, что при вращении к камере поворачивается
    // диагональ, а не сторона.
    let framed = (width * std::f32::consts::SQRT_2).max(height).max(1e-3);
    let distance = framed * CAMERA_DISTANCE_FACTOR;
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(
            distance * 0.62,
            distance * CAMERA_ELEVATION_FACTOR,
            distance * 0.78,
        )
        .looking_at(Vec3::ZERO, Vec3::Y),
        DistanceFog {
            color: options.backdrop,
            falloff: FogFalloff::Linear {
                start: distance * 2.2,
                end: distance * 6.0,
            },
            ..default()
        },
    ));

    // Двухточечная схема из демо: тёплый ключевой свет с тенями и холодная
    // заполняющая подсветка с противоположной стороны. Позиции масштабируются
    // вместе с товаром, иначе у крупных объектов свет оказался бы внутри них.
    commands.spawn((
        DirectionalLight {
            illuminance: 9_500.0,
            color: Color::srgb(1.0, 0.96, 0.88),
            shadows_enabled: true,
            ..default()
        },
        Transform::from_xyz(distance, distance * 1.6, distance * 0.8).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        PointLight {
            // Яркость точечного света падает с квадратом расстояния, поэтому
            // масштабируется тем же `framed`, что и сама дистанция: иначе у
            // мелких товаров заливка пересвечивала бы, а у крупных гасла.
            intensity: 250_000.0 * framed * framed,
            color: Color::srgb(0.65, 0.75, 1.0),
            range: distance * 6.0,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(-distance, distance, -distance * 0.7),
    ));

    // Подиум: тёмный диск с янтарным ободком — тот же приём, что «ленты» в
    // демо. Товар стоит НА подиуме, а не висит над ним: диск подводится ровно
    // под нижнюю точку тела, иначе объект выглядел бы оторванным от опоры —
    // как ошибка отрисовки, а не как витрина.
    //
    // Радиус диска считается от горизонтального размаха товара (`width` уже
    // посчитан в позе покоя), а не от габаритного радиуса: у высоких тел
    // (стол, лампа) габаритный радиус задаёт высота, и диск от него вышел бы
    // вдвое шире кадра.
    let podium_radius = (width / 2.0 * 1.6).max(radius * 0.35);
    let podium_thickness = podium_radius * 0.06;
    let bottom = -extent(Vec3::NEG_Y);
    // Верх диска — на уровне низа товара; центр цилиндра ниже на полтолщины.
    let podium_y = bottom - podium_thickness / 2.0;

    commands.spawn((
        Mesh3d(meshes.add(Cylinder::new(podium_radius, podium_thickness))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.13, 0.13, 0.15),
            perceptual_roughness: 0.9,
            ..default()
        })),
        Transform::from_xyz(0.0, podium_y, 0.0),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Torus::new(
            podium_radius * 0.985,
            podium_radius * 1.015,
        ))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.20, 0.16, 0.02),
            emissive: LinearRgba::rgb(1.4, 1.05, 0.18),
            perceptual_roughness: 0.6,
            ..default()
        })),
        Transform::from_xyz(0.0, podium_y + podium_thickness / 2.0, 0.0),
    ));

    // Сам товар: стоит в позе покоя и вращается вокруг вертикали.
    // В отличие от `spawn`, товар НЕ становится компонентом сущности —
    // физика в превью не нужна, и в сцене нет ни пола, ни плагина, который
    // стал бы его двигать.
    // Показ переворота начинается с позы «на грань назад»: товар доворачивается
    // до `rest` уже на глазах у зрителя. Иначе он появился бы в конечной позе, и
    // от переворота осталось бы только его завершённое состояние.
    let start = match options.face_turn_secs {
        Some(_) => Quat::from_rotation_y(-FACE_TURN_ANGLE) * rest,
        None => rest,
    };
    let mut root_cmd = commands.spawn((
        Transform::from_rotation(start),
        Visibility::default(),
        PreviewSubject {
            turn_speed: options.turn_speed,
        },
    ));
    if let Some(secs) = options.face_turn_secs {
        if secs > 0.0 {
            root_cmd.insert(FaceTurnAnim {
                left: FACE_TURN_ANGLE,
                speed: FACE_TURN_ANGLE / secs,
            });
        }
    }
    let root = root_cmd.id();
    tovar.spawn_visual(root, &mut commands, &mut meshes, &mut materials);

    if options.show_caption {
        spawn_caption(&mut commands, &mut fonts, &caption);
    }
}

/// Набор систем, в котором приложение создаёт и убирает превью
/// ([`spawn_preview_overlay`] / [`despawn_preview_overlay`]).
///
/// Системы плагина ([`PreviewOverlayPlugin`]) идут строго после него: они
/// доводят до ума уже созданные сущности — выставляют прямоугольник камеры и
/// слой рендера потомкам. Без явного порядка Bevy может запустить их в одном
/// кадре раньше спавна, и камера успеет нарисовать кадр без прямоугольника,
/// то есть во весь экран поверх основной сцены.
///
/// ```no_run
/// # use bevy::prelude::*;
/// # use libobj::{PreviewOverlayPlugin, PreviewSpawnSet};
/// # fn my_preview_control() {}
/// # let mut app = App::new();
/// app.add_plugins(PreviewOverlayPlugin)
///     .add_systems(Update, my_preview_control.in_set(PreviewSpawnSet));
/// ```
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct PreviewSpawnSet;

/// Плагин встроенного превью: вращает товар на подиуме и держит
/// прямоугольник превью-камеры подогнанным под окно.
///
/// Нужен только тем приложениям, которые показывают превью внутри своей
/// сцены ([`spawn_preview_overlay`]). Отдельному окну [`Tovar::preview`] он
/// не требуется — там те же системы регистрируются самостоятельно.
pub struct PreviewOverlayPlugin;

impl Plugin for PreviewOverlayPlugin {
    fn build(&self, app: &mut App) {
        // Порядок важен: `fit_preview_viewport` и `apply_preview_layer`
        // доводят до ума то, что создала система-владелец превью, поэтому
        // идут строго после неё в том же кадре. Иначе камера успела бы
        // отрисовать кадр без прямоугольника — то есть во весь экран,
        // поверх основной сцены.
        app.add_systems(
            Update,
            (fit_preview_viewport, apply_preview_layer, turntable, play_face_turn)
                .chain()
                .after(PreviewSpawnSet),
        );
    }
}

/// Метка всех сущностей встроенного превью ([`spawn_preview_overlay`]):
/// по ней превью целиком снимается со сцены одним запросом.
#[derive(Component)]
pub struct PreviewOverlay;

/// Слой рендера, на котором живёт встроенное превью.
///
/// Превью-камера видит ТОЛЬКО этот слой, а основная камера сцены — только
/// слой по умолчанию. Иначе товар из превью торчал бы посреди основной сцены
/// (он стоит в начале координат, где обычно уже что-то есть), а объекты сцены
/// лезли бы в кадр превью.
pub const PREVIEW_LAYER: usize = 7;

/// Показывает превью товара **внутри уже работающего приложения**: поверх
/// текущей сцены, в правом верхнем углу, отдельной камерой на своём слое
/// рендера.
///
/// В отличие от [`Tovar::preview`], которое поднимает собственное окно и
/// блокирует поток до его закрытия, этот вариант ничего не блокирует и
/// снимается вызовом [`despawn_preview_overlay`] — им можно открывать и
/// закрывать превью по нажатию клавиши, не выходя из основной сцены.
///
/// Товар передаётся по ссылке и остаётся у вызывающего: в превью уезжает
/// только его визуальное представление ([`Tovar::spawn_visual`]), поэтому
/// объект может продолжать жить в сцене своей физической жизнью.
///
/// `viewport` — доля ширины и высоты окна, которую занимает картинка превью.
pub fn spawn_preview_overlay(
    tovar: &dyn Tovar,
    viewport: Vec2,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    options: &PreviewOptions,
) {
    let layers = RenderLayers::layer(PREVIEW_LAYER);

    let radius = tovar.bounding_radius();
    let rest = resting_rotation(tovar);
    let extent = |dir: Vec3| (rest * tovar.support(rest.inverse() * dir)).dot(dir);
    let height = extent(Vec3::Y) + extent(Vec3::NEG_Y);
    let width = (extent(Vec3::X) + extent(Vec3::NEG_X)).max(extent(Vec3::Z) + extent(Vec3::NEG_Z));
    let framed = (width * std::f32::consts::SQRT_2).max(height).max(1e-3);
    let distance = framed * CAMERA_DISTANCE_FACTOR;

    // Камера превью рисуется ПОВЕРХ основной (`order` больше) и в свой
    // прямоугольник в углу экрана. `clear_color` непрозрачный — иначе сквозь
    // превью просвечивала бы основная сцена.
    commands.spawn((
        Camera3d::default(),
        Camera {
            order: 1,
            clear_color: ClearColorConfig::Custom(options.backdrop),
            // Камера рождается ВЫКЛЮЧЕННОЙ и включается только после того,
            // как `fit_preview_viewport` задаст ей прямоугольник. Иначе
            // первый кадр она рисует ещё без него — то есть во весь экран, и
            // превью на мгновение вспыхивает по центру, прежде чем уехать в
            // угол. Порядком систем это не лечится: камера появляется в мире
            // только после применения буфера команд, а рендер идёт в том же
            // кадре.
            is_active: false,
            ..default()
        },
        // Сам прямоугольник (`Camera::viewport`) выставляет система
        // `fit_preview_viewport`: размер кадра на момент спавна ещё не
        // обязан быть известен — и меняется при ресайзе.
        PreviewViewport(viewport, options.corner, options.margin),
        Transform::from_xyz(
            distance * 0.62,
            distance * CAMERA_ELEVATION_FACTOR,
            distance * 0.78,
        )
        .looking_at(Vec3::ZERO, Vec3::Y),
        layers.clone(),
        PreviewOverlay,
    ));

    // Свет — тот же двухточечный, но на слое превью: свет основной сцены
    // сюда не достаёт, товар без него был бы чёрным силуэтом.
    commands.spawn((
        DirectionalLight {
            illuminance: 9_500.0,
            color: Color::srgb(1.0, 0.96, 0.88),
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(distance, distance * 1.6, distance * 0.8)
            .looking_at(Vec3::ZERO, Vec3::Y),
        layers.clone(),
        PreviewOverlay,
    ));
    commands.spawn((
        PointLight {
            intensity: 250_000.0 * framed * framed,
            color: Color::srgb(0.65, 0.75, 1.0),
            range: distance * 6.0,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(-distance, distance, -distance * 0.7),
        layers.clone(),
        PreviewOverlay,
    ));

    // Подиум — как в отдельном окне.
    let podium_radius = (width / 2.0 * 1.6).max(radius * 0.35);
    let podium_thickness = podium_radius * 0.06;
    let podium_y = -extent(Vec3::NEG_Y) - podium_thickness / 2.0;
    commands.spawn((
        Mesh3d(meshes.add(Cylinder::new(podium_radius, podium_thickness))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.13, 0.13, 0.15),
            perceptual_roughness: 0.9,
            ..default()
        })),
        Transform::from_xyz(0.0, podium_y, 0.0),
        layers.clone(),
        PreviewOverlay,
    ));
    commands.spawn((
        Mesh3d(meshes.add(Torus::new(
            podium_radius * 0.985,
            podium_radius * 1.015,
        ))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.20, 0.16, 0.02),
            emissive: LinearRgba::rgb(1.4, 1.05, 0.18),
            perceptual_roughness: 0.6,
            ..default()
        })),
        Transform::from_xyz(0.0, podium_y + podium_thickness / 2.0, 0.0),
        layers.clone(),
        PreviewOverlay,
    ));

    // Сам товар в позе покоя, вращается той же системой `turntable`.
    let root = commands
        .spawn((
            Transform::from_rotation(rest),
            Visibility::default(),
            PreviewSubject {
                turn_speed: options.turn_speed,
            },
            layers,
            PreviewOverlay,
        ))
        .id();
    tovar.spawn_visual(root, commands, meshes, materials);

    // Слой рендера детям проставит система `apply_preview_layer`: здесь их
    // ещё нет — `spawn_visual` создаёт их через тот же буфер команд, а
    // связь `Children` появляется только после его применения к миру.
}

/// Проставляет слой рендера превью потомкам его корня.
///
/// Слой НЕ наследуется: `check_visibility` читает `RenderLayers` на самой
/// сущности, а меши корпуса и наклейки их не ставят — `spawn_visual` ничего
/// не знает про превью и одинаково работает и для сцены, и для карточки. Без
/// этой системы товар из превью торчал бы посреди основной сцены, а
/// превью-камера (она видит только свой слой) его бы не показывала.
///
/// Отдельной системой, а не командой при спавне: на момент `spawn_preview_overlay`
/// детей ещё нет — их создаёт `spawn_visual` через тот же буфер команд, и
/// связь `Children` появляется только после применения буфера к миру.
/// Система же запускается на следующем шаге `Update`, когда иерархия готова.
///
/// Метку [`PreviewOverlay`] потомкам не ставит: `despawn` рекурсивен и
/// снимает поддерево целиком, так что помеченный ребёнок означал бы второй
/// `despawn` по уже удалённой сущности — Bevy отвечает на это ошибкой
/// «entity does not exist».
fn apply_preview_layer(
    mut commands: Commands,
    // Именно `PreviewOverlay`, а не `PreviewSubject`: последний есть и у
    // товара в отдельном окне ([`Tovar::preview`]), где слоёв нет вовсе и
    // разметка загнала бы товар на слой, невидимый тамошней камере.
    roots: Query<Entity, (With<PreviewSubject>, With<PreviewOverlay>)>,
    children: Query<&Children>,
    already: Query<(), With<RenderLayers>>,
) {
    for root in &roots {
        for descendant in children.iter_descendants(root) {
            // Уже размеченные пропускаем: система идёт каждый кадр, а
            // повторная вставка компонента дёргала бы ECS впустую.
            if already.get(descendant).is_err() {
                commands
                    .entity(descendant)
                    .insert(RenderLayers::layer(PREVIEW_LAYER));
            }
        }
    }
}

/// Убирает встроенное превью со сцены целиком — вместе с камерой, светом,
/// подиумом и товаром.
///
/// Возвращает `true`, если превью было открыто (то есть вызов что-то снял).
pub fn despawn_preview_overlay(
    commands: &mut Commands,
    query: &Query<Entity, With<PreviewOverlay>>,
) -> bool {
    let mut removed = false;
    for entity in query.iter() {
        commands.entity(entity).despawn();
        removed = true;
    }
    removed
}

/// Угол кадра, в котором показывается встроенное превью.
///
/// Нужен потому, что у host-приложения свой HUD: непрозрачное превью,
/// поставленное поверх панели с кнопками, физически перекрывает управление.
/// Куда именно его убрать — знает приложение, а не библиотека.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewCorner {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
    /// По центру кадра. Для показа, который важнее HUD в момент показа:
    /// приложение само отвечает за то, чтобы такое превью не висело
    /// постоянно, иначе оно перекроет управление.
    Center,
}

/// Доля окна под картинку превью, её угол и доля-поле от края.
#[derive(Component)]
struct PreviewViewport(Vec2, PreviewCorner, f32);

/// Подгоняет прямоугольник превью-камеры под текущий размер окна.
///
/// Считать его один раз при спавне нельзя: на этот момент размер окна ещё не
/// обязан быть известен, а при ресайзе прямоугольник в пикселях разъехался бы
/// с окном — превью либо уползло бы за край, либо оставило чёрную полосу.
fn fit_preview_viewport(mut cameras: Query<(&mut Camera, &PreviewViewport)>) {
    for (mut camera, fraction) in &mut cameras {
        // Размер берётся у самой камеры, а НЕ у окна. `Window::physical_width`
        // под масштабированием рабочего стола возвращает не тот размер, что у
        // настоящего рендер-таргета (наблюдалось 1386 против фактических
        // 2772): посчитанный по нему прямоугольник уезжает в сторону, камера
        // рисует мимо кадра, и превью пропадает целиком.
        let Some(size) = camera.physical_target_size() else {
            continue; // таргет ещё не готов
        };
        if size.x == 0 || size.y == 0 {
            continue; // свёрнутое окно
        }

        // Поле — доля от кадра, а не фиксированные пиксели: так отступ
        // выглядит одинаково и на HiDPI, и на обычном экране. Приложение может
        // увеличить его, чтобы обойти собственные панели: превью непрозрачно и
        // рисуется поверх всего, поэтому всё, что оно накрывает, перестаёт
        // нажиматься.
        let margin = (size.y as f32 * fraction.2.max(0.0)) as u32;

        // Размер картинки ограничен кадром за вычетом полей: иначе на узком
        // окне прямоугольник вылез бы за край, и камера не нарисовала бы
        // ничего.
        let max = size.saturating_sub(UVec2::splat(margin * 2)).max(UVec2::ONE);
        let want = (size.as_vec2() * fraction.0).as_uvec2();
        let physical = want.min(max).max(UVec2::ONE);

        // Выбранный угол с отступом от края. Перезапись каждый кадр
        // безобидна: значения те же, пока не изменился размер кадра.
        // (`Viewport` не реализует `PartialEq`, сравнивать его нечем.)
        let far_x = size.x.saturating_sub(physical.x + margin);
        let far_y = size.y.saturating_sub(physical.y + margin);
        let position = match fraction.1 {
            PreviewCorner::TopLeft => UVec2::new(margin, margin),
            PreviewCorner::TopRight => UVec2::new(far_x, margin),
            PreviewCorner::BottomLeft => UVec2::new(margin, far_y),
            PreviewCorner::BottomRight => UVec2::new(far_x, far_y),
            // По центру поле не участвует: оно задаёт отступ от края, а у
            // центрированного кадра края нет.
            PreviewCorner::Center => (size.saturating_sub(physical)) / 2,
        };
        camera.viewport = Some(bevy::camera::Viewport {
            physical_position: position,
            physical_size: physical,
            ..default()
        });

        // Теперь, когда прямоугольник задан, камеру можно показывать.
        camera.is_active = true;
    }
}

/// Поворот из локальных координат товара в позу покоя — как товар лежал бы
/// на складе.
///
/// Ищется та плоская грань, на которую тело легло бы устойчивее всего, и
/// поворотом её нормаль ставится вниз. За «устойчивее всего» принимается
/// наибольшая площадь грани: чем шире опора, тем меньше шансов, что тело с
/// неё перевалится. Именно эту роль в демо играет ручной
/// `Quat::from_rotation_x(FRAC_PI_2)` для коробки и конверта — здесь тот же
/// разворот выводится из геометрии, а не задаётся руками, поэтому работает
/// и для форм, которых в демо нет.
///
/// Грани-аппроксимации кривизны (сегменты боковины цилиндра) кандидатами не
/// считаются: цилиндр не «лежит на сегменте», он либо стоит на торце, либо
/// катится по образующей — ставить его на грань-сегмент значило бы выбрать
/// случайный угол поворота вокруг оси. Если плоских граней нет вовсе, поза
/// остаётся исходной.
fn resting_rotation(tovar: &dyn Tovar) -> Quat {
    let widest = tovar
        .faces()
        .iter()
        .filter(|f| !f.curved_approximation)
        .max_by(|a, b| {
            face_area(a)
                .partial_cmp(&face_area(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });

    match widest {
        // Нормаль опорной грани — вниз: тело ложится на неё.
        Some(face) => Quat::from_rotation_arc(face.normal.normalize_or_zero(), Vec3::NEG_Y),
        None => Quat::IDENTITY,
    }
}

/// Площадь грани-четырёхугольника: сумма площадей двух треугольников.
fn face_area(face: &Face) -> f32 {
    let [a, b, c, d] = face.vertices;
    let abc = (b - a).cross(c - a).length();
    let acd = (c - a).cross(d - a).length();
    (abc + acd) / 2.0
}

/// Медленно поворачивает товар вокруг мировой вертикали, чтобы за один
/// оборот показать все его грани и наклейку.
fn turntable(time: Res<Time>, mut query: Query<(&mut Transform, &PreviewSubject), Without<FaceTurnAnim>>) {
    for (mut transform, subject) in &mut query {
        transform.rotate_y(subject.turn_speed * time.delta_secs());
    }
}

/// Проигрываемый поворот на грань: сколько осталось довернуть и за какое время.
///
/// Пока он есть, витринное вращение ([`turntable`]) для этого товара
/// отключено — иначе поворот на грань смешался бы с постоянной каруселью и
/// перестал читаться как отдельное движение.
#[derive(Component)]
struct FaceTurnAnim {
    /// Оставшийся угол, рад.
    left: f32,
    /// Угловая скорость, рад/с.
    speed: f32,
}

/// Доворачивает товар на одну грань и снимает с себя пометку.
fn play_face_turn(
    time: Res<Time>,
    mut commands: Commands,
    mut query: Query<(Entity, &mut Transform, &mut FaceTurnAnim)>,
) {
    for (entity, mut transform, mut anim) in &mut query {
        let step = (anim.speed * time.delta_secs()).min(anim.left);
        transform.rotate_y(step);
        anim.left -= step;
        if anim.left <= f32::EPSILON {
            // Дальше товар подхватит обычная витрина.
            commands.entity(entity).remove::<FaceTurnAnim>();
        }
    }
}

/// Характеристики товара для подписи: имя, масса, габариты, состояние
/// штрих-кода.
fn describe(tovar: &dyn Tovar) -> Caption {
    // Габариты — размах опорной функции по трём осям: то же, чем меряется
    // товар на складе (описанный параллелепипед), а не сумма размеров
    // отдельных примитивов.
    let size = Vec3::new(
        tovar.support(Vec3::X).x - tovar.support(Vec3::NEG_X).x,
        tovar.support(Vec3::Y).y - tovar.support(Vec3::NEG_Y).y,
        tovar.support(Vec3::Z).z - tovar.support(Vec3::NEG_Z).z,
    );
    let barcode = tovar.barcode();
    let face = tovar
        .faces()
        .get(barcode.face_index)
        .map(|f| f.name)
        .unwrap_or("?");

    Caption {
        title: tovar.name().to_string(),
        stats: format!(
            "масса {:.2} кг\n\
             габариты {:.2} × {:.2} × {:.2} м\n\
             граней {}\n\
             штрих-код: грань «{}», повреждение {:.0} %",
            tovar.mass(),
            size.x,
            size.y,
            size.z,
            tovar.faces().len(),
            face,
            barcode.damage * 100.0,
        ),
    }
}

struct Caption {
    title: String,
    stats: String,
}

fn spawn_caption(commands: &mut Commands, fonts: &mut Assets<Font>, caption: &Caption) {
    // Дефолтный шрифт Bevy не содержит кириллических глифов — русский текст
    // рисовался бы квадратами, поэтому в библиотеку вшит DejaVu Sans
    // (свободная лицензия Bitstream Vera, `assets/fonts` рядом с исходниками).
    let font = fonts.add(
        Font::try_from_bytes(include_bytes!("../assets/fonts/DejaVuSans.ttf").to_vec())
            .expect("DejaVuSans.ttf — валидный TTF"),
    );

    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(18.0),
                left: Val::Px(18.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                padding: UiRect::axes(Val::Px(16.0), Val::Px(12.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.03, 0.04, 0.07, 0.78)),
            BorderRadius::all(Val::Px(10.0)),
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new(caption.title.clone()),
                TextFont {
                    font: font.clone(),
                    font_size: 21.0,
                    ..default()
                },
                TextColor(Color::srgb(1.0, 0.84, 0.35)),
            ));
            panel.spawn((
                Text::new(caption.stats.clone()),
                TextFont {
                    font,
                    font_size: 15.0,
                    ..default()
                },
                TextColor(Color::srgb(0.90, 0.92, 0.95)),
            ));
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        BundleTovar, CanPackTovar, CanisterTovar, CylinderTovar, DumbbellTovar, LampTovar,
        ParallelogramTovar, PotTovar, TableTovar, TubusTovar,
    };

    /// Все формы, которые превью должно уметь показать.
    fn every_shape() -> Vec<Box<dyn Tovar>> {
        vec![
            Box::new(ParallelogramTovar::new(
                Vec2::new(0.6, 0.0),
                Vec2::new(0.0, 0.4),
                0.3,
                1.0,
            )),
            Box::new(CylinderTovar::new(0.4, 1.0, 1.0)),
            Box::new(LampTovar::standard(3.0)),
            Box::new(TableTovar::standard(8.0)),
            Box::new(DumbbellTovar::standard(5.0)),
            Box::new(PotTovar::standard(2.5)),
            Box::new(TubusTovar::standard(0.8)),
            Box::new(CanPackTovar::standard(3.0)),
            Box::new(BundleTovar::standard(4.0)),
            Box::new(CanisterTovar::standard(3.5)),
        ]
    }

    #[test]
    fn bounding_radius_covers_every_face_vertex() {
        // Габаритный радиус на то и габаритный: ни одна точка тела не должна
        // оказаться снаружи сферы этого радиуса, иначе камера превью
        // подрезала бы товар по краям кадра.
        for tovar in every_shape() {
            let radius = tovar.bounding_radius();
            for face in tovar.faces() {
                for v in face.vertices {
                    assert!(
                        v.length() <= radius + 1e-3,
                        "{}: вершина {v:?} (|v| = {}) вне габаритного радиуса {radius}",
                        tovar.name(),
                        v.length(),
                    );
                }
            }
        }
    }

    #[test]
    fn bounding_radius_is_positive_and_finite() {
        for tovar in every_shape() {
            let radius = tovar.bounding_radius();
            assert!(
                radius.is_finite() && radius > 0.0,
                "{}: габаритный радиус {radius}",
                tovar.name(),
            );
        }
    }

    #[test]
    fn cylinder_bounding_radius_reaches_rim_not_inscribed_square() {
        // Бок цилиндра аппроксимирован сегментами, вписанными в окружность:
        // перебор вершин граней дал бы радиус меньше настоящего. Габаритный
        // радиус обязан дотягиваться до ободка торца — sqrt(r² + (h/2)²).
        let (radius, height) = (0.4f32, 1.0f32);
        let can = CylinderTovar::new(radius, height, 1.0);
        let expected = (radius * radius + (height / 2.0) * (height / 2.0)).sqrt();
        let actual = can.bounding_radius();
        assert!(
            (actual - expected).abs() < 1e-3,
            "габаритный радиус {actual}, ожидался {expected}",
        );
    }

    #[test]
    fn caption_reports_real_size_and_barcode_face() {
        let can = CylinderTovar::new(0.4, 1.0, 2.0);
        let barcode_face = can.faces()[can.barcode().face_index].name;
        let caption = describe(&can);

        assert_eq!(caption.title, "Цилиндр");
        assert!(caption.stats.contains("2.00 кг"), "{}", caption.stats);
        // Габариты — описанный параллелепипед: 0.80 × 1.00 × 0.80.
        assert!(caption.stats.contains("1.00"), "{}", caption.stats);
        assert!(
            caption.stats.contains(barcode_face),
            "подпись должна назвать грань штрих-кода «{barcode_face}»: {}",
            caption.stats,
        );
    }

    #[test]
    fn every_shape_has_a_distinct_human_name() {
        let names: Vec<&str> = every_shape().iter().map(|t| t.name()).collect();
        for name in &names {
            assert!(!name.is_empty());
        }
        let mut unique = names.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), names.len(), "имена форм повторяются: {names:?}");
    }

    #[test]
    fn resting_pose_puts_a_flat_face_down() {
        // В позе покоя тело должно опираться на плоскую грань: нормаль хотя
        // бы одной настоящей (не аппроксимирующей кривизну) грани смотрит
        // вниз. Иначе товар в превью стоял бы на ребре или на углу.
        for tovar in every_shape() {
            let rest = resting_rotation(tovar.as_ref());
            let has_flat_face = tovar.faces().iter().any(|f| !f.curved_approximation);
            if !has_flat_face {
                continue;
            }
            let down_most = tovar
                .faces()
                .iter()
                .filter(|f| !f.curved_approximation)
                .map(|f| (rest * f.normal.normalize_or_zero()).dot(Vec3::NEG_Y))
                .fold(f32::MIN, f32::max);
            assert!(
                down_most > 0.999,
                "{}: ни одна плоская грань не смотрит вниз (лучшая {down_most})",
                tovar.name(),
            );
        }
    }

    #[test]
    fn konvert_rests_flat_not_on_its_edge() {
        // Конверт задан как призма с толщиной по локальной Z: без разворота
        // он стоял бы в кадре пластиной на ребре. В позе покоя его тонкая
        // ось должна стать вертикальной, а широкая грань — лечь вниз.
        use crate::factory::{ParallelogramFactory, TovarFactory, TovarKind};

        let konvert = ParallelogramFactory::default().create(TovarKind::Konvert);
        let rest = resting_rotation(&konvert);
        let extent = |dir: Vec3| (rest * konvert.support(rest.inverse() * dir)).dot(dir);

        let height = extent(Vec3::Y) + extent(Vec3::NEG_Y);
        let width = extent(Vec3::X) + extent(Vec3::NEG_X);
        let depth = extent(Vec3::Z) + extent(Vec3::NEG_Z);

        assert!(
            height < width && height < depth,
            "конверт должен лежать плашмя: высота {height}, стороны {width} и {depth}",
        );
    }

    #[test]
    fn resting_pose_is_a_pure_rotation() {
        // Поза покоя только поворачивает тело — она не должна ни растягивать
        // его, ни отражать: иначе габариты в подписи разошлись бы с картинкой.
        for tovar in every_shape() {
            let rest = resting_rotation(tovar.as_ref());
            assert!(
                (rest.length() - 1.0).abs() < 1e-4,
                "{}: поворот не единичный ({})",
                tovar.name(),
                rest.length(),
            );
        }
    }

    #[test]
    fn konvert_and_korobka_are_named_apart() {
        use crate::factory::{ParallelogramFactory, TovarFactory, TovarKind};

        let korobka = ParallelogramFactory::default().create(TovarKind::Korobka);
        let konvert = ParallelogramFactory::default().create(TovarKind::Konvert);
        assert_eq!(korobka.name(), "Коробка");
        assert_eq!(konvert.name(), "Конверт");
    }
}
