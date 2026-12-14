
use std::collections::BTreeSet;

use three_d::egui::{self, Color32, Pos2, Rect, Stroke};
use three_d::egui::PointerButton as MouseButton;

use super::viewport::{dist_to_segment, Projector, AXIS, SELECT};
use super::Editor;
use crate::actor::*;
use crate::math::*;
use crate::model::Model;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Points,
    Faces,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Move,
    Rotate,
    Scale,
}

#[derive(Clone)]
struct EditDrag {
    axis: usize,
    start_mouse: Pos2,
    start: Model,
    center: Vec3,
    dir2d: egui::Vec2,
    px_per_unit: f32,
    length: f32,
}

pub struct ModelEdit {
    pub actor: ActorId,
    pub pick: Pick,
    pub tool: Tool,
    pub points: BTreeSet<u32>,
    pub faces: BTreeSet<usize>,
    pub extrude_distance: f32,
    pub inset_amount: f32,
    pub spherize_amount: f32,
    pub round_tightness: f32,
    pub add_sides: u32,
    drag: Option<EditDrag>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AddShape {
    Cube,
    Cylinder,
    Cone,
    Sphere,
    Torus,
    Plane,
}

impl AddShape {
    const ALL: [AddShape; 6] = [AddShape::Cube, AddShape::Cylinder, AddShape::Cone, AddShape::Sphere, AddShape::Torus, AddShape::Plane];
    fn name(self) -> &'static str {
        match self {
            AddShape::Cube => "Cube",
            AddShape::Cylinder => "Cylinder",
            AddShape::Cone => "Cone",
            AddShape::Sphere => "Sphere",
            AddShape::Torus => "Torus (ring)",
            AddShape::Plane => "Plane",
        }
    }
    fn model(self, sides: u32) -> Model {
        match self {
            AddShape::Cube => Model::primitive(Shape::Cube, sides),
            AddShape::Cylinder => Model::primitive(Shape::Cylinder, sides),
            AddShape::Cone => Model::primitive(Shape::Cone, sides),
            AddShape::Sphere => Model::primitive(Shape::Sphere, sides),
            AddShape::Torus => Model::torus(sides, 0.4),
            AddShape::Plane => Model::primitive(Shape::Plane, sides),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Smooth,
    RoundEdges,
    Spherize,
    Relax,
    Add(AddShape),
    Extrude,
    Inset,
    Subdivide,
    Merge,
    Flip,
    Delete,
    SelectAll,
    Done,
}

impl Editor {
    pub fn start_modeling(&mut self) {
        if self.playing() {
            return;
        }
        let Some(id) = self.selected else {
            self.world.log("Select an actor with a mesh to model it");
            return;
        };
        let Some(a) = self.world.get(id) else { return };
        let Some(mesh) = &a.mesh else {
            self.world.log(format!("{} has no mesh to model", a.name));
            return;
        };
        if mesh.model.is_none() {
            let shape = mesh.shape;
            self.checkpoint();
            let a = self.world.get_mut(id).unwrap();
            a.mesh.as_mut().unwrap().model = Some(Model::from_shape(shape));
            let msg = format!("{} is now an editable mesh (made from a {})", a.name, shape.name());
            self.world.log(msg);
        }
        self.anim.pose_mode = false;
        self.drag = None;
        self.modeling = Some(ModelEdit {
            actor: id,
            pick: Pick::Faces,
            tool: Tool::Move,
            points: BTreeSet::new(),
            faces: BTreeSet::new(),
            extrude_distance: 0.5,
            inset_amount: 0.25,
            spherize_amount: 1.0,
            round_tightness: 0.8,
            add_sides: 16,
            drag: None,
        });
    }

    pub fn stop_modeling(&mut self) {
        self.modeling = None;
    }

    fn model_of(&self, id: ActorId) -> Option<&Model> {
        self.world.get(id)?.mesh.as_ref()?.model.as_ref()
    }

    fn model_mut(&mut self, id: ActorId) -> Option<&mut Model> {
        self.world.get_mut(id)?.mesh.as_mut()?.model.as_mut()
    }

    fn edit_points(&self) -> BTreeSet<u32> {
        let Some(me) = &self.modeling else { return BTreeSet::new() };
        let Some(model) = self.model_of(me.actor) else { return BTreeSet::new() };
        match me.pick {
            Pick::Points => me.points.clone(),
            Pick::Faces => model.points_of(&me.faces),
        }
    }

    fn run_op(&mut self, op: Op) {
        let Some(me) = &self.modeling else { return };
        let (id, pick, faces, points, dist, inset) =
            (me.actor, me.pick, me.faces.clone(), me.points.clone(), me.extrude_distance, me.inset_amount);
        let needs_faces = matches!(op, Op::Extrude | Op::Inset | Op::Subdivide | Op::Flip);
        if op == Op::Done {
            self.stop_modeling();
            return;
        }
        if op == Op::SelectAll {
            let Some(model) = self.model_of(id) else { return };
            let (np, nf) = (model.points.len() as u32, model.faces.len());
            let me = self.modeling.as_mut().unwrap();
            let everything = match pick {
                Pick::Points => me.points.len() as u32 == np,
                Pick::Faces => me.faces.len() == nf,
            };
            me.points = if everything { BTreeSet::new() } else { (0..np).collect() };
            me.faces = if everything { BTreeSet::new() } else { (0..nf).collect() };
            return;
        }
        if matches!(op, Op::Smooth | Op::RoundEdges | Op::Spherize | Op::Relax | Op::Add(_)) {
            let targets = {
                let sel = self.edit_points();
                if sel.is_empty() { self.model_of(id).map(|m| (0..m.points.len() as u32).collect()).unwrap_or_default() } else { sel }
            };
            let (spherize, tight, sides) = {
                let me = self.modeling.as_ref().unwrap();
                (me.spherize_amount, me.round_tightness, me.add_sides)
            };
            let at = self.model_of(id).map(|m| {
                let sel = self.edit_points();
                if sel.is_empty() { Vec3::ZERO } else { sel.iter().map(|p| m.points[*p as usize]).sum::<Vec3>() / sel.len() as f32 }
            });
            self.checkpoint();
            let Some(model) = self.model_mut(id) else { return };
            let before = model.faces.len();
            let mut select = BTreeSet::new();
            let msg = match op {
                Op::Smooth => {
                    model.smooth_subdivide();
                    format!("Smoothed: {before} faces → {} (press again for rounder)", model.faces.len())
                }
                Op::RoundEdges => {
                    model.round_edges(tight);
                    format!("Rounded the edges: {before} faces → {}", model.faces.len())
                }
                Op::Spherize => {
                    model.spherize(&targets, spherize);
                    format!("Spherized {} points", targets.len())
                }
                Op::Relax => {
                    model.relax(&targets, 0.5);
                    format!("Relaxed {} points", targets.len())
                }
                Op::Add(shape) => {
                    select = model.append(&shape.model(sides), at.unwrap_or_default());
                    format!("Added a {} (selected: move, rotate or scale it)", shape.name().to_lowercase())
                }
                _ => unreachable!(),
            };
            let me = self.modeling.as_mut().unwrap();
            me.points.clear();
            me.faces = select;
            if !me.faces.is_empty() {
                me.pick = Pick::Faces;
            }
            self.world.log(msg);
            return;
        }
        if needs_faces && (pick != Pick::Faces || faces.is_empty()) {
            self.world.log("Select some faces first (Faces mode, click a face)");
            return;
        }
        if op == Op::Merge && (pick != Pick::Points || points.len() < 2) {
            self.world.log("Select two or more points to merge (Points mode)");
            return;
        }
        if op == Op::Delete && faces.is_empty() && points.is_empty() {
            return;
        }
        self.checkpoint();
        let Some(model) = self.model_mut(id) else { return };
        let mut new_faces = faces.clone();
        let mut new_points = BTreeSet::new();
        let msg = match op {
            Op::Extrude => {
                new_faces = model.extrude(&faces, dist);
                format!("Extruded {} face(s) by {dist} m — drag the gizmo to adjust", faces.len())
            }
            Op::Inset => {
                new_faces = model.inset(&faces, inset);
                format!("Inset {} face(s)", faces.len())
            }
            Op::Subdivide => {
                new_faces = model.subdivide(&faces);
                format!("Subdivided {} face(s)", faces.len())
            }
            Op::Flip => {
                model.flip(&faces);
                format!("Flipped {} face(s)", faces.len())
            }
            Op::Merge => {
                model.merge(&points);
                new_faces.clear();
                format!("Merged {} points", points.len())
            }
            Op::Delete => {
                match pick {
                    Pick::Faces => model.delete_faces(&faces),
                    Pick::Points => model.delete_points(&points),
                }
                new_faces.clear();
                "Deleted selection".to_string()
            }
            _ => unreachable!(),
        };
        if op == Op::Merge {
            new_points.clear();
        }
        let me = self.modeling.as_mut().unwrap();
        me.faces = new_faces;
        me.points = new_points;
        self.world.log(msg);
    }

    fn modeling_keys(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() || ctx.input(|i| i.modifiers.command) {
            return;
        }
        use egui::Key;
        let k = |key| ctx.input(|i| i.key_pressed(key));
        let me = self.modeling.as_mut().unwrap();
        if k(Key::Num1) {
            me.pick = Pick::Points;
        }
        if k(Key::Num2) {
            me.pick = Pick::Faces;
        }
        if k(Key::W) {
            me.tool = Tool::Move;
        }
        if k(Key::Q) {
            me.tool = Tool::Rotate;
        }
        if k(Key::R) {
            me.tool = Tool::Scale;
        }
        let ops = [
            (Key::E, Op::Extrude),
            (Key::I, Op::Inset),
            (Key::D, Op::Subdivide),
            (Key::M, Op::Merge),
            (Key::N, Op::Flip),
            (Key::X, Op::Delete),
            (Key::Delete, Op::Delete),
            (Key::A, Op::SelectAll),
            (Key::S, Op::Smooth),
            (Key::B, Op::RoundEdges),
            (Key::O, Op::Spherize),
            (Key::L, Op::Relax),
        ];
        for (key, op) in ops {
            if k(key) {
                self.run_op(op);
            }
        }
    }

    pub(super) fn modeling_viewport(&mut self, ctx: &egui::Context, resp: &egui::Response, rect: Rect, painter: &egui::Painter) {
        let Some(id) = self.modeling.as_ref().map(|m| m.actor) else { return };
        let Some(a) = self.world.get(id) else {
            self.stop_modeling();
            return;
        };
        if a.mesh.as_ref().and_then(|m| m.model.as_ref()).is_none() {
            self.stop_modeling();
            return;
        }
        {
            let model = self.model_of(id).unwrap();
            let (np, nf) = (model.points.len() as u32, model.faces.len());
            let me = self.modeling.as_mut().unwrap();
            me.points.retain(|p| *p < np);
            me.faces.retain(|f| *f < nf);
        }
        let flying = resp.dragged_by(MouseButton::Secondary);
        if !flying {
            self.modeling_keys(ctx);
        }
        if self.model_of(id).is_none() {
            return;
        }
        let a = self.world.get(id).unwrap();
        let m4 = a.transform.matrix();
        let inv = m4.inverse();
        let cam = self.cam.clone();
        let proj = Projector { cam: &cam, rect };
        let hover = ctx.input(|i| i.pointer.hover_pos());
        let me = self.modeling.as_ref().unwrap();
        let (pick, tool) = (me.pick, me.tool);

        let sel_points = self.edit_points();
        let model = self.model_of(id).unwrap().clone();
        let center = (!sel_points.is_empty()).then(|| {
            sel_points.iter().map(|p| m4.transform_point3(model.points[*p as usize])).sum::<Vec3>() / sel_points.len() as f32
        });
        let gizmo = center.and_then(|c| {
            let length = (c - cam.position).length() * 0.16;
            let origin = proj.to_screen(c)?;
            let ends = [
                proj.to_screen(c + Vec3::X * length)?,
                proj.to_screen(c + Vec3::Y * length)?,
                proj.to_screen(c + Vec3::Z * length)?,
            ];
            Some((origin, ends, length, c))
        });
        let dragging = self.modeling.as_ref().unwrap().drag.clone();
        let hovered_axis = match (&gizmo, hover, &dragging) {
            (_, _, Some(d)) => Some(d.axis),
            (Some((o, ends, _, _)), Some(m), None) if resp.hovered() => (0..3)
                .map(|i| (i, dist_to_segment(m, *o, ends[i])))
                .filter(|(_, d)| *d < 9.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i),
            _ => None,
        };

        if resp.drag_started_by(MouseButton::Primary) {
            if let (Some(axis), Some((o, ends, length, c))) = (hovered_axis, gizmo) {
                let start_mouse = ctx.input(|i| i.pointer.press_origin()).unwrap_or_default();
                let v = ends[axis] - o;
                let px = v.length().max(1.0);
                self.checkpoint();
                self.modeling.as_mut().unwrap().drag = Some(EditDrag {
                    axis,
                    start_mouse,
                    start: model.clone(),
                    center: c,
                    dir2d: v / px,
                    px_per_unit: px / length,
                    length,
                });
            }
        }
        if let Some(d) = dragging {
            if resp.dragged_by(MouseButton::Primary) {
                let m = hover.unwrap_or(d.start_mouse);
                let pixels = (m - d.start_mouse).dot(d.dir2d);
                let mut units = pixels / d.px_per_unit;
                let (snap, shift) = (self.snap.active(ctx).then_some(self.snap), ctx.input(|i| i.modifiers.shift));
                let axis_v = [Vec3::X, Vec3::Y, Vec3::Z][d.axis];
                let op: Box<dyn Fn(Vec3) -> Vec3> = match tool {
                    Tool::Move => {
                        if let Some(s) = snap {
                            units = super::Snap::round(units, s.grid);
                        }
                        Box::new(move |w| w + axis_v * units)
                    }
                    Tool::Scale => {
                        let mut f = 1.0 + units / d.length.max(0.01);
                        if let Some(s) = snap {
                            f = super::Snap::round(f, s.scale);
                        }
                        let c = d.center;
                        Box::new(move |w| {
                            let r = w - c;
                            if shift {
                                c + r * f
                            } else {
                                c + r + axis_v * (r.dot(axis_v) * (f - 1.0))
                            }
                        })
                    }
                    Tool::Rotate => {
                        let mut deg = pixels * 0.5;
                        if let Some(s) = snap {
                            deg = super::Snap::round(deg, s.angle);
                        }
                        let q = Quat::from_axis_angle(axis_v, deg.to_radians());
                        let c = d.center;
                        Box::new(move |w| c + q * (w - c))
                    }
                };
                if let Some(model) = self.model_mut(id) {
                    for p in &sel_points {
                        let w = m4.transform_point3(d.start.points[*p as usize]);
                        model.points[*p as usize] = inv.transform_point3(op(w));
                    }
                }
            } else {
                self.modeling.as_mut().unwrap().drag = None;
            }
        }

        let model = self.model_of(id).unwrap().clone();
        let screen: Vec<Option<Pos2>> = model.points.iter().map(|p| proj.to_screen(m4.transform_point3(*p))).collect();
        let face_under = |m: Pos2| {
            let (o, dir) = proj.ray(m);
            model.ray_pick(inv.transform_point3(o), inv.transform_vector3(dir)).map(|(f, _)| f)
        };
        let point_under = |m: Pos2| {
            screen
                .iter()
                .enumerate()
                .filter_map(|(i, s)| s.map(|s| (i as u32, s.distance(m))))
                .filter(|(_, d)| *d < 12.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i)
        };
        if resp.clicked_by(MouseButton::Primary) && hovered_axis.is_none() {
            if let Some(m) = hover {
                let add = ctx.input(|i| i.modifiers.shift || i.modifiers.command);
                let me = self.modeling.as_mut().unwrap();
                match pick {
                    Pick::Points => {
                        let hit = point_under(m);
                        if !add {
                            me.points.clear();
                        }
                        if let Some(p) = hit {
                            if !me.points.remove(&p) {
                                me.points.insert(p);
                            }
                        }
                    }
                    Pick::Faces => {
                        let hit = face_under(m);
                        if !add {
                            me.faces.clear();
                        }
                        if let Some(f) = hit {
                            if !me.faces.remove(&f) {
                                me.faces.insert(f);
                            }
                        }
                    }
                }
            }
        }

        let me = self.modeling.as_ref().unwrap();
        let hovered_face = if pick == Pick::Faces && me.drag.is_none() && resp.hovered() { hover.and_then(face_under) } else { None };
        let mut fill_mesh = egui::Mesh::default();
        let mut outlines = Vec::new();
        for (f, face) in model.faces.iter().enumerate() {
            let sel = me.faces.contains(&f);
            if !sel && hovered_face != Some(f) {
                continue;
            }
            let poly: Option<Vec<Pos2>> = face.v.iter().map(|p| screen[*p as usize]).collect();
            let Some(mut poly) = poly else { continue };
            if poly.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
                continue;
            }
            let fill = if sel { Color32::from_rgba_unmultiplied(255, 150, 30, 70) } else { Color32::from_white_alpha(25) };
            for i in 1..poly.len().saturating_sub(1) {
                let (a, b, c) = (poly[0], poly[i], poly[i + 1]);
                if ((b - a).x * (c - a).y - (b - a).y * (c - a).x).abs() < 1.0 {
                    continue;
                }
                let base = fill_mesh.vertices.len() as u32;
                for p in [a, b, c] {
                    fill_mesh.colored_vertex(p, fill);
                }
                fill_mesh.add_triangle(base, base + 1, base + 2);
            }
            poly.dedup_by(|a, b| a.distance(*b) < 0.5);
            if poly.len() >= 2 {
                let stroke = if sel { Stroke::new(2.0f32, SELECT) } else { Stroke::new(1.5f32, Color32::from_white_alpha(160)) };
                outlines.push((poly, stroke));
            }
        }
        painter.add(egui::Shape::mesh(fill_mesh));
        for (poly, stroke) in outlines {
            for i in 0..poly.len() {
                painter.line_segment([poly[i], poly[(i + 1) % poly.len()]], stroke);
            }
        }
        for (a, b) in model.edges() {
            if let (Some(pa), Some(pb)) = (screen[a as usize], screen[b as usize]) {
                painter.line_segment([pa, pb], Stroke::new(1.0f32, Color32::from_rgba_unmultiplied(20, 20, 30, 170)));
            }
        }
        if pick == Pick::Points {
            let hovered_point = if me.drag.is_none() && resp.hovered() { hover.and_then(point_under) } else { None };
            for (i, s) in screen.iter().enumerate() {
                let Some(s) = s else { continue };
                let sel = me.points.contains(&(i as u32));
                let c = if sel { SELECT } else if hovered_point == Some(i as u32) { Color32::WHITE } else { Color32::from_rgb(30, 30, 40) };
                painter.rect_filled(Rect::from_center_size(*s, egui::vec2(7.0, 7.0)), 1.0, c);
                painter.rect_stroke(Rect::from_center_size(*s, egui::vec2(7.0, 7.0)), 1.0, Stroke::new(1.0f32, Color32::WHITE), egui::StrokeKind::Outside);
            }
        }
        if let Some((o, ends, _, _)) = gizmo {
            for i in 0..3 {
                let color = if hovered_axis == Some(i) { Color32::from_rgb(255, 240, 80) } else { AXIS[i] };
                painter.line_segment([o, ends[i]], Stroke::new(3.0f32, color));
                match tool {
                    Tool::Move => {
                        let dir = (ends[i] - o).normalized();
                        let side = egui::vec2(-dir.y, dir.x);
                        painter.add(egui::Shape::convex_polygon(
                            vec![ends[i] + dir * 12.0, ends[i] + side * 6.0, ends[i] - side * 6.0],
                            color,
                            Stroke::NONE,
                        ));
                    }
                    Tool::Rotate => {
                        painter.circle_filled(ends[i], 7.0, color);
                    }
                    Tool::Scale => {
                        painter.rect_filled(Rect::from_center_size(ends[i], egui::vec2(11.0, 11.0)), 1.0, color);
                    }
                }
            }
            painter.circle_filled(o, 4.0, Color32::WHITE);
        }
        painter.rect_stroke(rect.shrink(1.0), 0.0, Stroke::new(3.0f32, SELECT), egui::StrokeKind::Inside);

        self.modeling_toolbar(ctx, rect);
    }

    fn modeling_toolbar(&mut self, ctx: &egui::Context, rect: Rect) {
        let Some(me) = &self.modeling else { return };
        let name = self.world.get(me.actor).map(|a| a.name.clone()).unwrap_or_default();
        let (np, nf, smooth) = self.model_of(me.actor).map(|m| (m.points.len(), m.faces.len(), m.smooth)).unwrap_or_default();
        let mut op = None;
        let mut new_smooth = None;
        egui::Area::new(egui::Id::new("modeling_toolbar"))
            .fixed_pos(rect.left_top() + egui::vec2(8.0, 30.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    let me = self.modeling.as_mut().unwrap();
                    let faces_mode = me.pick == Pick::Faces;
                    let has_faces = faces_mode && !me.faces.is_empty();
                    let selected = if faces_mode { me.faces.len() } else { me.points.len() };
                    let what = if faces_mode { "face" } else { "point" };

                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("✏ MODELING").strong().color(SELECT));
                        ui.label(egui::RichText::new(&name).strong());
                        ui.label(egui::RichText::new(format!("{np} points · {nf} faces")).weak());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(egui::RichText::new("✔ Done Editing").strong()).on_hover_text("Leave Modeling mode (shortcut: Tab or Esc)").clicked() {
                                op = Some(Op::Done);
                            }
                        });
                    });
                    ui.separator();

                    let need_faces = "Select faces first: Faces (2), then click a face (Shift+click adds)";
                    egui::Grid::new("modeling_grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                        section(ui, "Select", "What clicking picks, and what the tools work on");
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut me.pick, Pick::Points, "⚫ Points  1").on_hover_text("Click points (corners) to select them");
                            ui.selectable_value(&mut me.pick, Pick::Faces, "■ Faces  2").on_hover_text("Click faces to select them");
                            if tool(ui, true, "All / None", "A", "Select everything, or nothing if everything is selected", "") {
                                op = Some(Op::SelectAll);
                            }
                            let text = if selected == 0 { format!("no {what}s selected") } else { format!("{selected} {what}{} selected", if selected == 1 { "" } else { "s" }) };
                            ui.label(egui::RichText::new(text).weak());
                        });
                        ui.end_row();

                        section(ui, "Transform", "What the gizmo does to the selection");
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut me.tool, Tool::Move, "Move  W").on_hover_text("Drag the arrows to move the selection");
                            ui.selectable_value(&mut me.tool, Tool::Rotate, "Rotate  Q").on_hover_text("Drag the rings to turn the selection");
                            ui.selectable_value(&mut me.tool, Tool::Scale, "Scale  R").on_hover_text("Drag the handles to resize the selection (Shift: all axes)");
                            ui.separator();
                            self.snap.ui(ui);
                        });
                        ui.end_row();

                        section(ui, "Faces", "Tools for the selected faces");
                        ui.horizontal(|ui| {
                            if tool(ui, has_faces, "Extrude", "E", "Pull the faces out by this distance, adding side walls (negative pushes in)", need_faces) {
                                op = Some(Op::Extrude);
                            }
                            ui.add(egui::DragValue::new(&mut me.extrude_distance).speed(0.05).range(-50.0..=50.0).suffix(" m")).on_hover_text("Extrude distance");
                            ui.separator();
                            if tool(ui, has_faces, "Inset", "I", "Make a smaller copy inside each face, with a ring of faces around it", need_faces) {
                                op = Some(Op::Inset);
                            }
                            percent(ui, &mut me.inset_amount, 0.01..=0.95, "How far in: 25% = a quarter of the way to the middle");
                            ui.separator();
                            if tool(ui, has_faces, "Subdivide", "D", "Split each face into smaller ones (for more detail)", need_faces) {
                                op = Some(Op::Subdivide);
                            }
                            if tool(ui, has_faces, "Flip", "N", "Turn faces inside out (if a face looks missing or dark, it's facing the wrong way)", need_faces) {
                                op = Some(Op::Flip);
                            }
                        });
                        ui.end_row();

                        let on = if selected == 0 { "the whole mesh" } else { "the selection" };
                        section(ui, "Round", "Make shapes round. Smooth and Round Edges work on the whole mesh");
                        ui.horizontal(|ui| {
                            if tool(ui, true, "Smooth", "S", "Round off the whole mesh: every face splits into 4 and corners soften. A cube becomes a ball; press again for smoother", "") {
                                op = Some(Op::Smooth);
                            }
                            ui.separator();
                            if tool(ui, true, "Round Edges", "B", "Round the edges and corners of the whole mesh, keeping its shape (a box becomes a rounded box)", "") {
                                op = Some(Op::RoundEdges);
                            }
                            percent(ui, &mut me.round_tightness, 0.0..=0.98, "Tightness: higher = sharper edges, smaller rounding");
                            ui.separator();
                            if tool(ui, true, "Spherize", "O", &format!("Push the points of {on} onto a ball. Tip: Subdivide a cube 2-3 times first"), "") {
                                op = Some(Op::Spherize);
                            }
                            percent(ui, &mut me.spherize_amount, 0.0..=1.0, "Strength: 100% = a perfect ball");
                            ui.separator();
                            if tool(ui, true, "Relax", "L", &format!("Even out bumps and dents in {on} (press again for more)"), "") {
                                op = Some(Op::Relax);
                            }
                        });
                        ui.end_row();

                        section(ui, "Shading", "How light falls on the faces");
                        ui.horizontal(|ui| {
                            let mut on = smooth > 0.0;
                            if ui.checkbox(&mut on, "Smooth Shading").on_hover_text("Hide the facets on round shapes: light blends across gentle edges, sharp ones stay crisp").changed() {
                                new_smooth = Some(if on { 50.0 } else { 0.0 });
                            }
                            if on {
                                let mut angle = smooth;
                                let r = ui.add(egui::DragValue::new(&mut angle).range(1.0..=180.0).speed(1.0).prefix("edges under ").suffix("°"));
                                if r.on_hover_text("Edges where faces meet at less than this angle look smooth; sharper edges stay crisp. 180° = smooth everywhere").changed() {
                                    new_smooth = Some(angle);
                                }
                            }
                        });
                        ui.end_row();

                        section(ui, "Add", "Add a new shape into this mesh");
                        ui.horizontal(|ui| {
                            ui.menu_button("➕ Add Shape ⏷", |ui| {
                                for s in AddShape::ALL {
                                    if ui.button(s.name()).clicked() {
                                        op = Some(Op::Add(s));
                                        ui.close();
                                    }
                                }
                            })
                            .response
                            .on_hover_text("Add a shape 1 m across at the selection (or the middle), selected so you can move and scale it");
                            ui.add(egui::DragValue::new(&mut me.add_sides).range(3..=64).suffix(" sides")).on_hover_text("Sides around round shapes: more = smoother, but more faces");
                        });
                        ui.end_row();

                        section(ui, "Edit", "Join or remove parts");
                        ui.horizontal(|ui| {
                            let merge_ok = !faces_mode && me.points.len() >= 2;
                            if tool(ui, merge_ok, "Merge", "M", "Weld the selected points into one (at their middle)", "Select two or more points first: Points (1), then Shift+click points") {
                                op = Some(Op::Merge);
                            }
                            if tool(ui, selected > 0, "Delete", "X", &format!("Delete the selected {what}s (and the faces they're part of)"), "Select something to delete first") {
                                op = Some(Op::Delete);
                            }
                        });
                        ui.end_row();
                    });

                    ui.separator();
                    let hint = if selected == 0 {
                        "Click to select (Shift+click adds) · drag a texture onto a face · right mouse + WASD to fly"
                    } else if faces_mode {
                        "Drag the gizmo to move the selected faces · Esc deselects · Ctrl+Z undoes"
                    } else {
                        "Drag the gizmo to move the selected points · Esc deselects · Ctrl+Z undoes"
                    };
                    ui.label(egui::RichText::new(hint).weak().small());
                });
            });
        if let Some(v) = new_smooth {
            let id = self.modeling.as_ref().unwrap().actor;
            self.checkpoint();
            if let Some(m) = self.model_mut(id) {
                m.smooth = v;
            }
        }
        if let Some(op) = op {
            self.run_op(op);
        }
    }
}

fn section(ui: &mut egui::Ui, name: &str, tip: &str) {
    ui.label(egui::RichText::new(name.to_uppercase()).small().strong().color(Color32::from_gray(150))).on_hover_text(tip);
}

fn tool(ui: &mut egui::Ui, enabled: bool, name: &str, key: &str, tip: &str, why_not: &str) -> bool {
    let text = egui::RichText::new(format!("{name}  {key}"));
    let r = ui.add_enabled(enabled, egui::Button::new(text)).on_hover_text(tip);
    let r = if why_not.is_empty() { r } else { r.on_disabled_hover_text(format!("{tip}\n\n{why_not}")) };
    r.clicked()
}

fn percent(ui: &mut egui::Ui, v: &mut f32, range: std::ops::RangeInclusive<f32>, tip: &str) {
    let mut p = *v * 100.0;
    let r = ui.add(egui::DragValue::new(&mut p).range(*range.start() * 100.0..=*range.end() * 100.0).speed(0.5).suffix("%")).on_hover_text(tip);
    if r.changed() {
        *v = p / 100.0;
    }
}


impl Editor {
    pub fn save_model(&mut self, id: ActorId) {
        let Some(a) = self.world.get(id) else { return };
        let Some(model) = a.mesh.as_ref().and_then(|m| m.model.clone()) else { return };
        let base: String = a
            .name
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' { c.to_ascii_lowercase() } else { '_' })
            .collect::<String>()
            .trim_matches('_')
            .to_string();
        let base = if base.is_empty() { "model".to_string() } else { base };
        let mut path = format!("{}/{base}.ron", crate::model::MODEL_DIR);
        let mut n = 2;
        while std::path::Path::new(&path).exists() {
            path = format!("{}/{base}_{n}.ron", crate::model::MODEL_DIR);
            n += 1;
        }
        match model.save(&path) {
            Ok(()) => self.note(super::toast::Kind::Ok, format!("Saved model to {path} (find it in the Content tab)")),
            Err(e) => self.note(super::toast::Kind::Error, format!("Couldn't save model: {e}")),
        };
    }

    pub fn place_model(&mut self, path: &str, at: Option<Vec3>) {
        let mut model = match Model::load(path) {
            Ok(m) => m,
            Err(e) => {
                self.world.log(format!("Couldn't load model: {e}"));
                return;
            }
        };
        let name = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let (center, half) = model.bounds();
        let ground = at.unwrap_or_else(|| self.drop_point());
        let mut actor = Actor::cube(self.world.unique_name(&name));
        if !model.clips.is_empty() {
            let clips = std::mem::take(&mut model.clips);
            let autoplay = clips[0].name.clone();
            actor.animation = Some(crate::anim::AnimationComponent { clips, autoplay, ..Default::default() });
        }
        actor.mesh.as_mut().unwrap().model = Some(model);
        actor.transform.position = ground + Vec3::new(-center.x, half.y - center.y, -center.z);
        self.checkpoint();
        let id = self.world.spawn(actor);
        self.selected = Some(id);
        self.world.log(format!("Placed model {name}"));
    }
}
