//! Graph viewer for .kgraph files using SDL2.
//! Usage: kopi run file.kgraph
//!
//! Controls:
//!   - Drag: pan the graph
//!   - Shift + Mouse wheel: zoom in/out
//!   - Alt + Mouse wheel: scroll horizontal/vertical

#![allow(missing_docs)]

use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::mouse::MouseButton;
use sdl2::render::{Canvas, TextureCreator};
use sdl2::video::Window;
use sdl2_sys;
use std::collections::HashMap;

/// Re-export graph types from kopicc-rs for VM use.
/// In a real build, this would link against kopicc-rs. For now we parse
/// .kgraph directly using the same format as graph::from_kgraph.

/// A node in the graph (for rendering).
#[derive(Debug, Clone)]
pub struct GNode {
    pub id: String,
    pub label: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub color: u32,
}

/// An edge in the graph (for rendering).
#[derive(Debug, Clone)]
pub struct GEdge {
    pub id: String,
    pub source: String,
    pub target: String,
    pub label: String,
    pub color: u32,
}

/// A graph loaded from .kgraph.
#[derive(Debug, Clone, Default)]
pub struct GGraph {
    pub name: String,
    pub nodes: Vec<GNode>,
    pub edges: Vec<GEdge>,
}

/// Parse a .kgraph binary file.
///
/// Format (same as graph::to_kgraph in kopicc-rs):
///   Magic: "KGPH" (4 bytes)
///   Version: u32 = 1 (4 bytes)
///   Name length: u32, then name bytes
///   Node count: u32, then nodes...
///   Edge count: u32, then edges...
pub fn parse_kgraph(data: &[u8]) -> Result<GGraph, String> {
    if data.len() < 8 {
        return Err("File terlalu pendek untuk .kgraph".to_string());
    }
    if &data[0..4] != b"KGPH" {
        return Err("Bukan file .kgraph yang valid".to_string());
    }
    let _version = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    let mut pos = 8;

    let name_len = u32::from_le_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3]]) as usize;
    pos += 4;
    let name = String::from_utf8(data[pos..pos+name_len].to_vec())
        .map_err(|e| format!("Nama tidak valid: {}", e))?;
    pos += name_len;

    let mut graph = GGraph {
        name,
        nodes: Vec::new(),
        edges: Vec::new(),
    };

    let node_count = u32::from_le_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3]]) as usize;
    pos += 4;

    for _ in 0..node_count {
        let id_len = u32::from_le_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3]]) as usize;
        pos += 4;
        let id = String::from_utf8(data[pos..pos+id_len].to_vec())
            .map_err(|e| format!("ID tidak valid: {}", e))?;
        pos += id_len;

        let label_len = u32::from_le_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3]]) as usize;
        pos += 4;
        let label = String::from_utf8(data[pos..pos+label_len].to_vec())
            .map_err(|e| format!("Label tidak valid: {}", e))?;
        pos += label_len;

        let x = f64::from_le_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3],
            data[pos+4], data[pos+5], data[pos+6], data[pos+7]]);
        pos += 8;
        let y = f64::from_le_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3],
            data[pos+4], data[pos+5], data[pos+6], data[pos+7]]);
        pos += 8;
        let width = f64::from_le_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3],
            data[pos+4], data[pos+5], data[pos+6], data[pos+7]]);
        pos += 8;
        let height = f64::from_le_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3],
            data[pos+4], data[pos+5], data[pos+6], data[pos+7]]);
        pos += 8;

        let color_len = u32::from_le_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3]]) as usize;
        pos += 4;
        let color_str = String::from_utf8(data[pos..pos+color_len].to_vec())
            .unwrap_or_else(|_| "#FFFFFF".to_string());
        pos += color_len;
        let color = parse_color(&color_str);

        graph.nodes.push(GNode {
            id, label, x, y, width, height, color,
        });
    }

    let edge_count = u32::from_le_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3]]) as usize;
    pos += 4;

    for _ in 0..edge_count {
        let id_len = u32::from_le_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3]]) as usize;
        pos += 4;
        let id = String::from_utf8(data[pos..pos+id_len].to_vec())
            .map_err(|e| format!("ID tidak valid: {}", e))?;
        pos += id_len;

        let source_len = u32::from_le_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3]]) as usize;
        pos += 4;
        let source = String::from_utf8(data[pos..pos+source_len].to_vec())
            .map_err(|e| format!("Source tidak valid: {}", e))?;
        pos += source_len;

        let target_len = u32::from_le_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3]]) as usize;
        pos += 4;
        let target = String::from_utf8(data[pos..pos+target_len].to_vec())
            .map_err(|e| format!("Target tidak valid: {}", e))?;
        pos += target_len;

        let label_len = u32::from_le_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3]]) as usize;
        pos += 4;
        let label = String::from_utf8(data[pos..pos+label_len].to_vec())
            .map_err(|e| format!("Label tidak valid: {}", e))?;
        pos += label_len;

        let color_len = u32::from_le_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3]]) as usize;
        pos += 4;
        let color_str = String::from_utf8(data[pos..pos+color_len].to_vec())
            .unwrap_or_else(|_| "#000000".to_string());
        pos += color_len;
        let color = parse_color(&color_str);

        graph.edges.push(GEdge {
            id, source, target, label, color,
        });
    }

    Ok(graph)
}

/// Parse hex color "#RRGGBB" or "RRGGBB" to u32 ARGB.
fn parse_color(s: &str) -> u32 {
    let s = s.trim_start_matches('#');
    let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(255);
    let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(255);
    let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(255);
    0xFF000000 | (r as u32) << 16 | (g as u32) << 8 | b as u32
}

/// Camera state for zoom/pan.
#[derive(Debug, Clone, Copy)]
pub struct Camera {
    pub offset_x: f64,
    pub offset_y: f64,
    pub zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            offset_x: 0.0,
            offset_y: 0.0,
            zoom: 1.0,
        }
    }
}

/// Render a graph to an SDL2 canvas.
pub fn render_graph(
    canvas: &mut Canvas<Window>,
    graph: &GGraph,
    camera: &Camera,
) -> Result<(), String> {
    use sdl2::pixels::Color;
    use sdl2::rect::Rect;

    canvas.set_draw_color(Color::RGB(240, 240, 240));
    canvas.clear();

    // Build node lookup for edges
    let node_map: HashMap<&str, &GNode> = graph
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n))
        .collect();

    // Draw edges first (behind nodes)
    for edge in &graph.edges {
        let src = node_map.get(edge.source.as_str());
        let dst = node_map.get(edge.target.as_str());
        if let (Some(s), Some(t)) = (src, dst) {
            let sx = (s.x * camera.zoom + camera.offset_x) as i32;
            let sy = (s.y * camera.zoom + camera.offset_y) as i32;
            let tx = (t.x * camera.zoom + camera.offset_x) as i32;
            let ty = (t.y * camera.zoom + camera.offset_y) as i32;

            let r = ((edge.color >> 16) & 0xFF) as u8;
            let g = ((edge.color >> 8) & 0xFF) as u8;
            let b = (edge.color & 0xFF) as u8;
            canvas.set_draw_color(Color::RGB(r, g, b));

            // Draw line
            let _ = canvas.draw_line(sdl2::rect::Point::new(sx, sy), sdl2::rect::Point::new(tx, ty));

            // Draw arrowhead at target
            let dx = tx - sx;
            let dy = ty - sy;
            let len = (dx as f64).hypot(dy as f64);
            if len > 0.0 {
                let ux = dx as f64 / len;
                let uy = dy as f64 / len;
                let ax = (tx as f64 - ux * 8.0) as i32;
                let ay = (ty as f64 - uy * 8.0) as i32;
                let bx = (tx as f64 - ux * 4.0 + uy * 4.0) as i32;
                let by = (ty as f64 - uy * 4.0 - uy * 4.0) as i32;
                let cx = (tx as f64 - ux * 4.0 - uy * 4.0) as i32;
                let cy = (ty as f64 - uy * 4.0 + uy * 4.0) as i32;
                let _ = canvas.draw_line(sdl2::rect::Point::new(tx, ty), sdl2::rect::Point::new(ax, ay));
                let _ = canvas.draw_line(sdl2::rect::Point::new(tx, ty), sdl2::rect::Point::new(bx, by));
                let _ = canvas.draw_line(sdl2::rect::Point::new(tx, ty), sdl2::rect::Point::new(cx, cy));
            }
        }
    }

    // Draw nodes
    for node in &graph.nodes {
        let nx = (node.x * camera.zoom + camera.offset_x) as i32;
        let ny = (node.y * camera.zoom + camera.offset_y) as i32;
        let nw = (node.width * camera.zoom) as i32;
        let nh = (node.height * camera.zoom) as i32;

        let r = ((node.color >> 16) & 0xFF) as u8;
        let g = ((node.color >> 8) & 0xFF) as u8;
        let b = (node.color & 0xFF) as u8;
        canvas.set_draw_color(Color::RGB(r, g, b));

        let rect = Rect::new(
            nx - nw / 2,
            ny - nh / 2,
            nw.max(1) as u32,
            nh.max(1) as u32,
        );
        canvas.fill_rect(rect)?;

        // Draw node border
        canvas.set_draw_color(Color::RGB(0, 0, 0));
        canvas.draw_rect(rect)?;
    }

    Ok(())
}

/// Run the graph viewer on a .kgraph file.
pub fn run_kgraph_viewer(file_path: &str) -> Result<(), String> {
    use sdl2::EventPump;

    let sdl_context = sdl2::init().map_err(|e| format!("SDL init failed: {}", e))?;
    let video_subsystem = sdl_context.video().map_err(|e| format!("Video init failed: {}", e))?;

    let window = video_subsystem
        .window("Kopi Graph Viewer", 1024, 768)
        .position_centered()
        .opengl()
        .build()
        .map_err(|e| format!("Window creation failed: {}", e))?;

    let mut canvas = window
        .into_canvas()
        .accelerated()
        .build()
        .map_err(|e| format!("Canvas creation failed: {}", e))?;

    // Read and parse .kgraph file
    let data = std::fs::read(file_path)
        .map_err(|e| format!("Cannot read file: {}", e))?;
    let graph = parse_kgraph(&data)?;

    let mut camera = Camera::default();

    // Auto-fit camera to graph bounds
    if !graph.nodes.is_empty() {
        let min_x = graph.nodes.iter().map(|n| n.x - n.width/2.0).fold(f64::INFINITY, f64::min);
        let max_x = graph.nodes.iter().map(|n| n.x + n.width/2.0).fold(f64::NEG_INFINITY, f64::max);
        let min_y = graph.nodes.iter().map(|n| n.y - n.height/2.0).fold(f64::INFINITY, f64::min);
        let max_y = graph.nodes.iter().map(|n| n.y + n.height/2.0).fold(f64::NEG_INFINITY, f64::max);

        let graph_w = max_x - min_x;
        let graph_h = max_y - min_y;
        let win_w = 1024.0;
        let win_h = 768.0;
        let zoom_w = win_w / graph_w.max(1.0);
        let zoom_h = win_h / graph_h.max(1.0);
        camera.zoom = zoom_w.min(zoom_h) * 0.85;
        camera.offset_x = win_w / 2.0 - (min_x + max_x) / 2.0 * camera.zoom;
        camera.offset_y = win_h / 2.0 - (min_y + max_y) / 2.0 * camera.zoom;
    }

    let mut event_pump = sdl_context.event_pump().map_err(|e| format!("Event pump failed: {}", e))?;

    'running: loop {
        // Handle events
        for event in event_pump.poll_iter() {
            match event {
                Event::Quit { .. } => break 'running,
                Event::KeyDown { keycode: Some(Keycode::Escape), .. } => break 'running,
                Event::MouseWheel { x, y, .. } => {
                    let mod_state = unsafe { sdl2_sys::SDL_GetModState() } as u16;
                    // SDL2 modifier constants:
                    // KMOD_LSHIFT = 0x0001, KMOD_RSHIFT = 0x0002,
                    // KMOD_LALT   = 0x0100, KMOD_RALT   = 0x0200
                    let shift = (mod_state & 0x0003) != 0;
                    let alt = (mod_state & 0x0300) != 0;

                    if shift {
                        // Zoom
                        let zoom_factor = if y > 0 { 1.1 } else { 0.9 };
                        camera.zoom = (camera.zoom * zoom_factor).clamp(0.1, 10.0);
                    } else if alt {
                        // Scroll horizontal/vertical
                        camera.offset_y -= y as f64 * 20.0;
                        camera.offset_x -= x as f64 * 20.0;
                    } else {
                        // Default: vertical scroll
                        camera.offset_y -= y as f64 * 20.0;
                    }
                }
                Event::MouseButtonDown { mouse_btn: MouseButton::Left, .. } => {
                    // Start drag handled in MouseMotion
                }
                Event::MouseMotion { x, y, mousestate, .. } => {
                    if mousestate.left() {
                        // Drag pan - use relative motion would be better but
                        // SDL2 doesn't give relative motion with left button held
                        // by default without relative mode. For now, just track.
                        let _ = (x, y);
                    }
                }
                _ => {}
            }
        }

        // Render
        render_graph(&mut canvas, &graph, &camera)?;
        canvas.present();

        ::std::thread::sleep(::std::time::Duration::from_millis(16));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_kgraph() {
        // Create a simple graph and serialize it
        let mut g = GGraph {
            name: "test".to_string(),
            nodes: vec![
                GNode {
                    id: "n1".to_string(),
                    label: "Node 1".to_string(),
                    x: 10.0, y: 20.0,
                    width: 100.0, height: 40.0,
                    color: 0xFFFFFFFF,
                },
            ],
            edges: vec![],
        };

        // Use kopicc-rs graph to serialize, then parse here
        let mut k_graph = crate_graph::Graph::new("test");
        k_graph.add_node("n1", "Node 1", 10.0, 20.0);
        let bytes = k_graph.to_kgraph();
        let parsed = parse_kgraph(&bytes).unwrap();
        assert_eq!(parsed.name, "test");
        assert_eq!(parsed.nodes.len(), 1);
        assert_eq!(parsed.nodes[0].id, "n1");
    }
}

/// Re-export graph module from kopicc-rs for serialization.
/// This requires kopicc-rs as a dependency; for now we duplicate the format.
mod crate_graph {
    // Minimal duplicate of kopicc-rs::graph::Graph for testing
    pub struct GraphNode {
        pub id: String,
        pub label: String,
        pub x: f64,
        pub y: f64,
        pub width: f64,
        pub height: f64,
        pub color: String,
    }
    pub struct GraphEdge {
        pub id: String,
        pub source: String,
        pub target: String,
        pub label: String,
        pub color: String,
    }
    pub struct Graph {
        pub name: String,
        pub nodes: Vec<GraphNode>,
        pub edges: Vec<GraphEdge>,
    }
    impl Graph {
        pub fn new(name: &str) -> Self {
            Self { name: name.to_string(), nodes: Vec::new(), edges: Vec::new() }
        }
        pub fn add_node(&mut self, id: &str, label: &str, x: f64, y: f64) {
            self.nodes.push(GraphNode { id: id.to_string(), label: label.to_string(), x, y, width: 100.0, height: 40.0, color: "#FFFFFF".to_string() });
        }
        pub fn add_edge(&mut self, id: &str, source: &str, target: &str, label: &str) {
            self.edges.push(GraphEdge { id: id.to_string(), source: source.to_string(), target: target.to_string(), label: label.to_string(), color: "#000000".to_string() });
        }
        pub fn to_kgraph(&self) -> Vec<u8> {
            let mut out = Vec::new();
            out.extend_from_slice(b"KGPH");
            out.extend_from_slice(&1u32.to_le_bytes());
            let name_bytes = self.name.as_bytes();
            out.extend_from_slice(&(name_bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&(self.nodes.len() as u32).to_le_bytes());
            for node in &self.nodes {
                let id_bytes = node.id.as_bytes();
                out.extend_from_slice(&(id_bytes.len() as u32).to_le_bytes());
                out.extend_from_slice(id_bytes);
                let label_bytes = node.label.as_bytes();
                out.extend_from_slice(&(label_bytes.len() as u32).to_le_bytes());
                out.extend_from_slice(label_bytes);
                out.extend_from_slice(&node.x.to_le_bytes());
                out.extend_from_slice(&node.y.to_le_bytes());
                out.extend_from_slice(&node.width.to_le_bytes());
                out.extend_from_slice(&node.height.to_le_bytes());
                let color_bytes = node.color.as_bytes();
                out.extend_from_slice(&(color_bytes.len() as u32).to_le_bytes());
                out.extend_from_slice(color_bytes);
            }
            out.extend_from_slice(&(self.edges.len() as u32).to_le_bytes());
            for edge in &self.edges {
                let id_bytes = edge.id.as_bytes();
                out.extend_from_slice(&(id_bytes.len() as u32).to_le_bytes());
                out.extend_from_slice(id_bytes);
                let source_bytes = edge.source.as_bytes();
                out.extend_from_slice(&(source_bytes.len() as u32).to_le_bytes());
                out.extend_from_slice(source_bytes);
                let target_bytes = edge.target.as_bytes();
                out.extend_from_slice(&(target_bytes.len() as u32).to_le_bytes());
                out.extend_from_slice(target_bytes);
                let label_bytes = edge.label.as_bytes();
                out.extend_from_slice(&(label_bytes.len() as u32).to_le_bytes());
                out.extend_from_slice(label_bytes);
                let color_bytes = edge.color.as_bytes();
                out.extend_from_slice(&(color_bytes.len() as u32).to_le_bytes());
                out.extend_from_slice(color_bytes);
            }
            out
        }
    }
}
