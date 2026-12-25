//! 3D-модели проекта: разбор STL и 3MF, картинка и сетка для просмотра.
//!
//! Файлы скачаны откуда угодно, поэтому размер, распаковка и число
//! треугольников ограничены, а испорченная модель — это «нет модели».

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, Read, Seek};

use quick_xml::events::{BytesStart, Event};

/// Три вершины, миллиметры.
pub(crate) type Triangle = [[f32; 3]; 3];
/// Строки матрицы 3MF: точка умножается слева.
type Transform = [f32; 12];

const MAX_BYTES: u64 = 300 * 1024 * 1024;
const MAX_TRIANGLES: usize = 3_000_000;
/// Столько хватает глазу, и телефон крутит это без рывков.
const SHOWN_TRIANGLES: usize = 60_000;
const IDENTITY: Transform = [1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.];

/// Модели пластины: номер объекта и который он по счёту среди таких же.
type Models = Vec<(u32, usize)>;

/// Что лежит на пластине 3MF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlateLayout {
    /// Номер с единицы.
    pub index: u32,
    /// Название пластины или единственной модели на ней.
    pub name: Option<String>,
    /// Сколько одинаковых моделей; у разных — 1.
    pub copies: u32,
    models: Models,
}

/// Модель STL: двоичная или текстовая.
pub(crate) fn stl(file: impl Read) -> Option<Vec<Triangle>> {
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let float = |at: usize| {
        let part = bytes.get(at..at + 4)?.try_into().ok()?;
        Some(f32::from_le_bytes(part))
    };
    let count = bytes
        .get(80..84)
        .and_then(|part| part.try_into().ok())
        .map_or(0, |part| u32::from_le_bytes(part) as usize);
    // Двоичный файл тоже может начинаться со слова `solid`: решает размер.
    let size = count.checked_mul(50)?.checked_add(84)?;
    let binary = count > 0
        && if bytes.starts_with(b"solid") {
            size == bytes.len()
        } else {
            size <= bytes.len()
        };
    let triangles = if binary {
        if count > MAX_TRIANGLES {
            return None;
        }
        (0..count)
            .filter_map(|index| {
                let vertex = |corner: usize| {
                    let at = 84 + index * 50 + 12 + corner * 12;
                    Some([float(at)?, float(at + 4)?, float(at + 8)?])
                };
                Some([vertex(0)?, vertex(1)?, vertex(2)?])
            })
            .collect()
    } else {
        let text = String::from_utf8_lossy(&bytes);
        let vertices: Vec<[f32; 3]> = text
            .lines()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                if words.next() != Some("vertex") {
                    return None;
                }
                let mut number = || words.next()?.parse().ok();
                Some([number()?, number()?, number()?])
            })
            .take(MAX_TRIANGLES * 3)
            .collect();
        vertices
            .chunks_exact(3)
            .map(|corner| [corner[0], corner[1], corner[2]])
            .collect()
    };
    placed(triangles)
}

/// Пластины файла 3MF; у файла не из слайсера список пуст.
pub(crate) fn plates(file: impl Read + Seek) -> Vec<PlateLayout> {
    zip::ZipArchive::new(file)
        .ok()
        .and_then(|mut archive| layouts(&mut archive))
        .unwrap_or_default()
}

fn attribute(tag: &BytesStart<'_>, name: &str) -> Option<String> {
    let value = tag.try_get_attribute(name).ok()??;
    Some(value.unescape_value().ok()?.trim().to_owned())
}

fn number<T: std::str::FromStr>(tag: &BytesStart<'_>, name: &str) -> Option<T> {
    attribute(tag, name)?.parse().ok()
}

fn layouts<R: Read + Seek>(archive: &mut zip::ZipArchive<R>) -> Option<Vec<PlateLayout>> {
    let mut config = String::new();
    archive
        .by_name("Metadata/model_settings.config")
        .ok()?
        .take(16 * 1024 * 1024)
        .read_to_string(&mut config)
        .ok()?;
    let mut reader = quick_xml::Reader::from_str(&config);
    // Объект: название и число граней; по ним узнаются одинаковые модели.
    let mut objects: HashMap<u32, (String, String)> = HashMap::new();
    let mut found: Vec<(u32, String, Models)> = Vec::new();
    let (mut object, mut in_part, mut in_plate) = (None, false, false);
    loop {
        match reader.read_event().ok()? {
            Event::Start(tag) | Event::Empty(tag) => {
                let key = attribute(&tag, "key").unwrap_or_default();
                let value = || attribute(&tag, "value").unwrap_or_default();
                match tag.name().as_ref() {
                    b"object" => {
                        object = number(&tag, "id");
                        in_part = false;
                    }
                    b"part" => in_part = true,
                    b"plate" => {
                        in_plate = true;
                        found.push((0, String::new(), Vec::new()));
                    }
                    b"metadata" if in_plate => {
                        let Some((index, name, models)) = found.last_mut() else {
                            continue;
                        };
                        match key.as_str() {
                            "plater_id" => *index = value().parse().unwrap_or(0),
                            "plater_name" => *name = value(),
                            "object_id" => {
                                if let Ok(id) = value().parse() {
                                    models.push((id, 0));
                                }
                            }
                            "instance_id" => {
                                if let Some((_, copy)) = models.last_mut() {
                                    *copy = value().parse().unwrap_or(0);
                                }
                            }
                            _ => {}
                        }
                    }
                    b"metadata" if !in_part => {
                        if let Some(id) = object {
                            let entry = objects.entry(id).or_default();
                            if key == "name" {
                                entry.0 = value();
                            } else if let Some(faces) = attribute(&tag, "face_count") {
                                entry.1 = faces;
                            }
                        }
                    }
                    _ => {}
                }
            }
            Event::End(tag) => match tag.name().as_ref() {
                b"object" => object = None,
                b"plate" => in_plate = false,
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    let several = found.len() > 1;
    Some(
        found
            .into_iter()
            .filter(|(index, _, models)| *index > 0 && !models.is_empty())
            .map(|(index, name, models)| {
                let kinds: HashSet<_> = models.iter().map(|(id, _)| objects.get(id)).collect();
                let same = kinds.len() == 1;
                let model = (several && same)
                    .then(|| kinds.into_iter().next().flatten())
                    .flatten()
                    // Имя файла говорит о детали, «MeshBody1» из САПР — нет.
                    .and_then(|(name, _)| {
                        let (title, kind) = name.rsplit_once('.')?;
                        matches!(
                            kind.to_lowercase().as_str(),
                            "stl" | "step" | "stp" | "obj" | "3mf"
                        )
                        .then(|| title.to_owned())
                    });
                PlateLayout {
                    index,
                    name: Some(name)
                        .filter(|name| !name.is_empty())
                        .or(model)
                        .filter(|name| !name.is_empty()),
                    copies: if same {
                        u32::try_from(models.len()).unwrap_or(1)
                    } else {
                        1
                    },
                    models,
                }
            })
            .collect(),
    )
}

#[derive(Debug, Default)]
struct Object {
    vertices: Vec<[f32; 3]>,
    faces: Vec<[u32; 3]>,
    /// Файл (пусто — тот же), объект и место.
    components: Vec<(String, u32, Transform)>,
}

#[derive(Debug, Default)]
struct Model {
    objects: HashMap<u32, Object>,
    items: Vec<(u32, Transform)>,
}

fn transform(tag: &BytesStart<'_>) -> Transform {
    attribute(tag, "transform")
        .and_then(|text| {
            let numbers: Option<Vec<f32>> =
                text.split_whitespace().map(|n| n.parse().ok()).collect();
            numbers?.try_into().ok()
        })
        .unwrap_or(IDENTITY)
}

/// Сначала `inner`, затем `outer`.
fn combined(inner: &Transform, outer: &Transform) -> Transform {
    std::array::from_fn(|at| {
        let (row, column) = (at / 3, at % 3);
        let sum: f32 = (0..3)
            .map(|k| inner[row * 3 + k] * outer[k * 3 + column])
            .sum();
        if row == 3 {
            sum + outer[9 + column]
        } else {
            sum
        }
    })
}

fn moved(point: [f32; 3], by: &Transform) -> [f32; 3] {
    std::array::from_fn(|column| {
        (0..3).map(|k| point[k] * by[k * 3 + column]).sum::<f32>() + by[9 + column]
    })
}

fn model(source: impl BufRead) -> Option<Model> {
    let mut reader = quick_xml::Reader::from_reader(source);
    let (mut buffer, mut found) = (Vec::new(), Model::default());
    let mut current = 0;
    let mut faces = 0;
    loop {
        buffer.clear();
        match reader.read_event_into(&mut buffer).ok()? {
            Event::Start(tag) | Event::Empty(tag) => match tag.local_name().as_ref() {
                b"object" => {
                    current = number(&tag, "id")?;
                    found.objects.insert(current, Object::default());
                }
                b"vertex" => {
                    let vertex = [number(&tag, "x")?, number(&tag, "y")?, number(&tag, "z")?];
                    found.objects.get_mut(&current)?.vertices.push(vertex);
                }
                b"triangle" => {
                    faces += 1;
                    if faces > MAX_TRIANGLES {
                        return None;
                    }
                    let face = [
                        number(&tag, "v1")?,
                        number(&tag, "v2")?,
                        number(&tag, "v3")?,
                    ];
                    found.objects.get_mut(&current)?.faces.push(face);
                }
                b"component" => {
                    let path = attribute(&tag, "p:path").unwrap_or_default();
                    let part = (path, number(&tag, "objectid")?, transform(&tag));
                    found.objects.get_mut(&current)?.components.push(part);
                }
                b"item" => found
                    .items
                    .push((number(&tag, "objectid")?, transform(&tag))),
                _ => {}
            },
            Event::Eof => return Some(found),
            _ => {}
        }
    }
}

/// Части файла читаются по мере надобности, вместе не больше `MAX_BYTES`.
struct Parts<R> {
    archive: zip::ZipArchive<R>,
    models: BTreeMap<String, Model>,
    left: u64,
    /// Сколько объектов ещё можно разместить: ссылки умножают друг друга.
    objects: usize,
}

impl<R: Read + Seek> Parts<R> {
    fn load(&mut self, path: &str) -> Option<()> {
        if !self.models.contains_key(path) {
            let file = self.archive.by_name(path.trim_start_matches('/')).ok()?;
            self.left = self.left.checked_sub(file.size())?;
            // Размер в заголовке может врать.
            let limit = file.size();
            let found = model(std::io::BufReader::new(file.take(limit)))?;
            self.models.insert(path.to_owned(), found);
        }
        Some(())
    }

    fn collect(
        &mut self,
        path: &str,
        id: u32,
        place: &Transform,
        depth: usize,
        into: &mut Vec<Triangle>,
    ) -> Option<()> {
        self.objects = self.objects.checked_sub(1)?;
        self.load(path)?;
        let object = self.models.get(path)?.objects.get(&id)?;
        if into.len() + object.faces.len() > MAX_TRIANGLES || depth > 8 {
            return None;
        }
        for face in &object.faces {
            let corner = |at: usize| {
                let vertex = object.vertices.get(usize::try_from(face[at]).ok()?)?;
                Some(moved(*vertex, place))
            };
            into.push([corner(0)?, corner(1)?, corner(2)?]);
        }
        for (file, id, inner) in object.components.clone() {
            let file = if file.is_empty() { path } else { &file };
            self.collect(file, id, &combined(&inner, place), depth + 1, into)?;
        }
        Some(())
    }
}

/// Модель из 3MF. На пластине с одинаковыми копиями берётся одна: в сборке
/// нужна сама деталь, а не её раскладка на столе.
pub(crate) fn threemf(file: impl Read + Seek, plate: Option<u32>) -> Option<Vec<Triangle>> {
    const ROOT: &str = "3D/3dmodel.model";
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let layouts = layouts(&mut archive).unwrap_or_default();
    let mut parts = Parts {
        archive,
        models: BTreeMap::new(),
        left: MAX_BYTES,
        objects: 20_000,
    };
    parts.load(ROOT)?;
    let mut items = parts.models.get(ROOT)?.items.clone();
    if let Some(layout) = layouts
        .iter()
        .find(|layout| layout.index == plate.unwrap_or(1))
    {
        let shown = if layout.copies > 1 {
            1
        } else {
            layout.models.len()
        };
        items = layout.models[..shown]
            .iter()
            .filter_map(|(id, copy)| {
                items
                    .iter()
                    .filter(|(object, _)| object == id)
                    .nth(*copy)
                    .copied()
            })
            .collect();
    }
    let mut triangles = Vec::new();
    for (id, place) in items {
        parts.collect(ROOT, id, &place, 0, &mut triangles)?;
    }
    placed(triangles)
}

fn bounds(triangles: &[Triangle]) -> ([f32; 3], [f32; 3]) {
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for point in triangles.iter().flatten() {
        for axis in 0..3 {
            low[axis] = low[axis].min(point[axis]);
            high[axis] = high[axis].max(point[axis]);
        }
    }
    (low, high)
}

/// Ставит модель серединой в начало координат и низом на стол, упрощая
/// слишком подробную.
fn placed(mut triangles: Vec<Triangle>) -> Option<Vec<Triangle>> {
    triangles.retain(|triangle| triangle.iter().flatten().all(|n| n.abs() < 1e6));
    if triangles.is_empty() {
        return None;
    }
    let (low, high) = bounds(&triangles);
    let shift = [
        f32::midpoint(low[0], high[0]),
        f32::midpoint(low[1], high[1]),
        low[2],
    ];
    for point in triangles.iter_mut().flatten() {
        for axis in 0..3 {
            point[axis] -= shift[axis];
        }
    }
    let side = (0..3).map(|a| high[a] - low[a]).fold(0.0, f32::max);
    let mut cells = 512.0;
    while triangles.len() > SHOWN_TRIANGLES && cells > 16.0 {
        triangles = simplified(&triangles, side / cells);
        cells *= 0.7;
    }
    Some(triangles)
}

/// Вершины из одной ячейки сливаются в первую, схлопнутые грани уходят.
#[allow(clippy::cast_possible_truncation)]
fn simplified(triangles: &[Triangle], cell: f32) -> Vec<Triangle> {
    let mut first: HashMap<[i32; 3], [f32; 3]> = HashMap::new();
    triangles
        .iter()
        .filter_map(|triangle| {
            let keys = triangle.map(|point| point.map(|n| (n / cell).round() as i32));
            if keys[0] == keys[1] || keys[1] == keys[2] || keys[0] == keys[2] {
                return None;
            }
            Some(std::array::from_fn(|at| {
                *first.entry(keys[at]).or_insert(triangle[at])
            }))
        })
        .collect()
}

/// Числа подряд, младший байт первым.
pub(crate) fn bytes(triangles: &[Triangle]) -> Vec<u8> {
    triangles
        .iter()
        .flatten()
        .flatten()
        .flat_map(|n| n.to_le_bytes())
        .collect()
}

/// Картинка модели сверху-сбоку на прозрачном фоне.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
pub(crate) fn picture(triangles: &[Triangle]) -> Option<Vec<u8>> {
    const WIDTH: usize = 480;
    const HEIGHT: usize = 360;
    /// Рисуется крупнее и усредняется: края без лесенки.
    const SCALE: usize = 2;
    let (wide, tall) = (WIDTH * SCALE, HEIGHT * SCALE);
    // Поворот вокруг вертикали и наклон; Y экрана — вниз, Z — к зрителю.
    let ((sin, cos), (tilt, level)) = ((-0.6_f32).sin_cos(), 0.55_f32.sin_cos());
    let turned: Vec<Triangle> = triangles
        .iter()
        .map(|triangle| {
            triangle.map(|[x, y, z]| {
                let (x, y) = (x * cos - y * sin, x * sin + y * cos);
                [x, -(z * level + y * tilt), z * tilt - y * level]
            })
        })
        .collect();
    let (low, high) = bounds(&turned);
    let zoom = (wide as f32 * 0.88 / (high[0] - low[0]).max(1e-3))
        .min(tall as f32 * 0.84 / (high[1] - low[1]).max(1e-3));
    let middle = [
        f32::midpoint(low[0], high[0]),
        f32::midpoint(low[1], high[1]),
    ];
    let mut depth = vec![f32::NEG_INFINITY; wide * tall];
    let mut light = vec![0.0_f32; wide * tall];
    for triangle in &turned {
        let [a, b, c] = triangle.map(|[x, y, z]| {
            [
                (x - middle[0]) * zoom + wide as f32 / 2.0,
                (y - middle[1]) * zoom + tall as f32 / 2.0,
                z,
            ]
        });
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < 1e-6 {
            continue;
        }
        let shade = shade(triangle);
        let range = |axis: usize, end: usize| {
            let low = a[axis].min(b[axis]).min(c[axis]).floor().max(0.0) as usize;
            let high = a[axis].max(b[axis]).max(c[axis]).ceil().max(0.0) as usize;
            low..(high + 1).min(end)
        };
        for y in range(1, tall) {
            for x in range(0, wide) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let u = ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) / area;
                let v = ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) / area;
                let w = 1.0 - u - v;
                if u < 0.0 || v < 0.0 || w < 0.0 {
                    continue;
                }
                let z = u * a[2] + v * b[2] + w * c[2];
                let at = y * wide + x;
                if z > depth[at] {
                    depth[at] = z;
                    light[at] = shade;
                }
            }
        }
    }
    let mut pixels = Vec::with_capacity(WIDTH * HEIGHT * 4);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let (mut sum, mut covered) = (0.0, 0.0);
            for at in 0..SCALE * SCALE {
                let index = (y * SCALE + at / SCALE) * wide + x * SCALE + at % SCALE;
                if depth[index] > f32::NEG_INFINITY {
                    sum += light[index];
                    covered += 1.0;
                }
            }
            let tone = if covered > 0.0 { sum / covered } else { 0.0 };
            pixels.extend([222.0, 226.0, 232.0].map(|channel: f32| (channel * tone) as u8));
            pixels.push((255.0 * covered / (SCALE * SCALE) as f32) as u8);
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, WIDTH as u32, HEIGHT as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&pixels).ok()?;
    writer.finish().ok()?;
    Some(out)
}

/// Яркость грани: свет сверху слева. Нормаль считается по вершинам и
/// смотрит на зрителя, потому что в чужих STL она бывает любой.
fn shade([a, b, c]: &Triangle) -> f32 {
    let (u, v): ([f32; 3], [f32; 3]) = (
        std::array::from_fn(|i| b[i] - a[i]),
        std::array::from_fn(|i| c[i] - a[i]),
    );
    let normal = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let length = normal.iter().map(|n| n * n).sum::<f32>().sqrt().max(1e-12);
    let side = if normal[2] < 0.0 { -1.0 } else { 1.0 };
    let [x, y, z] = normal.map(|n| n * side / length);
    (0.34 + 0.62 * (-0.42 * x - 0.72 * y + 0.55 * z).max(0.0)).min(1.0)
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};

    use super::*;

    const FACE: Triangle = [[0., 0., 5.], [10., 0., 5.], [0., 20., 25.]];

    fn binary(header: &[u8], count: u32, faces: &[Triangle]) -> Vec<u8> {
        let mut out = vec![0; 80];
        out[..header.len()].copy_from_slice(header);
        out.extend(count.to_le_bytes());
        for face in faces {
            out.extend([0; 12]);
            out.extend(bytes(&[*face]));
            out.extend([0; 2]);
        }
        out
    }

    fn package(entries: &[(&str, &str)]) -> Cursor<Vec<u8>> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in entries {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .expect("entry");
            writer.write_all(body.as_bytes()).expect("body");
        }
        writer.finish().expect("zip")
    }

    #[test]
    fn stl_is_read_in_both_formats() {
        // Середина в начале координат, низ на столе.
        let expected = vec![[[-5., -10., 0.], [5., -10., 0.], [-5., 10., 20.]]];
        // Двоичный файл, который начинается как текстовый.
        for header in [&b"solid part"[..], b"model"] {
            assert_eq!(stl(&binary(header, 1, &[FACE])[..]), Some(expected.clone()));
        }
        let text = "solid p\nfacet normal 0 0 1\nouter loop\nvertex 0 0 5\n\
                    vertex 1e1 0 5\nvertex 0 20 25\nendloop\nendfacet\nendsolid p\n";
        assert_eq!(stl(text.as_bytes()), Some(expected));
    }

    #[test]
    fn broken_stl_is_not_a_model() {
        for body in [
            Vec::new(),
            b"solid empty\nendsolid".to_vec(),
            // Обещает миллиард граней, а есть одна.
            binary(b"bad", 1_000_000_000, &[FACE]),
            binary(b"nan", 1, &[[[f32::NAN; 3]; 3]]),
        ] {
            assert_eq!(stl(&body[..]), None);
        }
    }

    const MESH: &str = r#"<model><resources><object id="1"><mesh>
        <vertices><vertex x="0" y="0" z="0"/><vertex x="10" y="0" z="0"/><vertex x="0" y="4" z="2"/></vertices>
        <triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object></resources></model>"#;

    /// Как у Bambu Studio: сетка в отдельном файле, пластины в настройках.
    fn bambu() -> Cursor<Vec<u8>> {
        let root = r#"<model xmlns:p="x"><resources>
            <object id="2"><components><component p:path="/3D/Objects/a.model" objectid="1" transform="2 0 0 0 1 0 0 0 1 0 0 0"/></components></object>
            <object id="3"><components><component p:path="/3D/Objects/a.model" objectid="1"/></components></object>
            </resources><build><item objectid="2" transform="1 0 0 0 1 0 0 0 1 100 0 0"/>
            <item objectid="3"/><item objectid="3" transform="1 0 0 0 1 0 0 0 1 50 0 0"/></build></model>"#;
        let settings = r#"<config>
            <object id="2"><metadata key="name" value="Стойка.STL"/><metadata face_count="1"/>
              <part id="1"><metadata key="name" value="чужое"/></part></object>
            <object id="3"><metadata key="name" value="Клипса.stl"/><metadata face_count="1"/></object>
            <plate><metadata key="plater_id" value="1"/><metadata key="plater_name" value=""/>
              <model_instance><metadata key="object_id" value="2"/><metadata key="instance_id" value="0"/></model_instance></plate>
            <plate><metadata key="plater_id" value="2"/><metadata key="plater_name" value="Клипсы"/>
              <model_instance><metadata key="object_id" value="3"/><metadata key="instance_id" value="0"/></model_instance>
              <model_instance><metadata key="object_id" value="3"/><metadata key="instance_id" value="1"/></model_instance></plate>
            </config>"#;
        package(&[
            ("3D/3dmodel.model", root),
            ("3D/Objects/a.model", MESH),
            ("Metadata/model_settings.config", settings),
        ])
    }

    #[test]
    fn bambu_plates_are_named_and_counted() {
        let found: Vec<_> = plates(bambu())
            .into_iter()
            .map(|plate| (plate.index, plate.name, plate.copies))
            .collect();
        assert_eq!(
            found,
            [
                (1, Some("Стойка".to_owned()), 1),
                (2, Some("Клипсы".to_owned()), 2)
            ]
        );
    }

    #[test]
    fn mesh_follows_components_and_plates() {
        let width = |plate| {
            let mesh = threemf(bambu(), plate).expect("mesh");
            let (low, high) = bounds(&mesh);
            (mesh.len(), high[0] - low[0])
        };
        // Масштаб ссылки применён; две клипсы показаны одной.
        assert_eq!(width(Some(1)), (1, 20.0));
        assert_eq!(width(Some(2)), (1, 10.0));
        // Файл не из слайсера: всё, что в нём есть.
        let plain = MESH.replace("</model>", r#"<build><item objectid="1"/></build></model>"#);
        assert!(threemf(package(&[("3D/3dmodel.model", &plain)]), None).is_some());
        assert!(threemf(package(&[("other", "")]), None).is_none());
        assert!(threemf(Cursor::new(b"not a zip".to_vec()), None).is_none());
    }

    #[test]
    fn a_model_that_contains_itself_is_refused() {
        let root = r#"<model><resources><object id="1"><components><component objectid="1"/>
            <component objectid="1"/></components></object></resources>
            <build><item objectid="1"/></build></model>"#;
        assert!(threemf(package(&[("3D/3dmodel.model", root)]), None).is_none());
    }

    #[test]
    #[allow(clippy::cast_precision_loss)]
    fn detailed_model_is_simplified_and_drawn() {
        let side = 300;
        let wave = |x: usize, y: usize| {
            let (x, y) = (x as f32, y as f32);
            [x, y, (x / 20.0).sin() * 10.0 + 12.0]
        };
        let faces: Vec<Triangle> = (0..side * side)
            .flat_map(|at| {
                let (x, y) = (at % side, at / side);
                [
                    [wave(x, y), wave(x + 1, y), wave(x, y + 1)],
                    [wave(x + 1, y), wave(x + 1, y + 1), wave(x, y + 1)],
                ]
            })
            .collect();
        let mesh = placed(faces).expect("mesh");
        assert!(
            (5_000..=SHOWN_TRIANGLES).contains(&mesh.len()),
            "{}",
            mesh.len()
        );
        let (low, high) = bounds(&mesh);
        assert!(high[0] - low[0] > 290.0);
        let picture = picture(&mesh).expect("png");
        assert!(crate::printer_files::is_preview(&picture));
    }
}
