//! Graph data structure and exporters for Kopi graph editor.
//! Supports .graphml (yEd) and .kgraph (binary, Kopi native) formats.

use std::collections::HashMap;
use std::io::Write;

/// A node in the graph.
#[derive(Debug, Clone)]
pub struct GraphNode {
    /// Unique node identifier.
    pub id: String,
    /// Display label.
    pub label: String,
    /// X coordinate.
    pub x: f64,
    /// Y coordinate.
    pub y: f64,
    /// Node width.
    pub width: f64,
    /// Node height.
    pub height: f64,
    /// Node fill color (hex string like "#FFFFFF").
    pub color: String,
}

/// An edge in the graph.
#[derive(Debug, Clone)]
pub struct GraphEdge {
    /// Unique edge identifier.
    pub id: String,
    /// Source node id.
    pub source: String,
    /// Target node id.
    pub target: String,
    /// Edge label text.
    pub label: String,
    /// Edge stroke color (hex string like "#000000").
    pub color: String,
}

/// A graph with nodes and edges.
#[derive(Debug, Clone, Default)]
pub struct Graph {
    /// Graph name.
    pub name: String,
    /// Graph nodes.
    pub nodes: Vec<GraphNode>,
    /// Graph edges.
    pub edges: Vec<GraphEdge>,
}

impl Graph {
    /// Create a new empty graph with the given name.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            nodes: Vec::new(),
            edges: Vec::new(),
        }
    }

    /// Add a node to the graph.
    pub fn add_node(&mut self, id: &str, label: &str, x: f64, y: f64) {
        self.nodes.push(GraphNode {
            id: id.to_string(),
            label: label.to_string(),
            x,
            y,
            width: 100.0,
            height: 40.0,
            color: "#FFFFFF".to_string(),
        });
    }

    /// Add an edge to the graph.
    pub fn add_edge(&mut self, id: &str, source: &str, target: &str, label: &str) {
        self.edges.push(GraphEdge {
            id: id.to_string(),
            source: source.to_string(),
            target: target.to_string(),
            label: label.to_string(),
            color: "#000000".to_string(),
        });
    }

    /// Escape XML special characters.
    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    }

    /// Export as GraphML (.graphml) for yEd editor.
    pub fn to_graphml(&self) -> String {
        let mut out = String::new();
        out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        out.push_str("<graphml xmlns=\"http://graphml.graphdrawing.org/xmlns\"\n");
        out.push_str("  xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"\n");
        out.push_str("  xsi:schemaLocation=\"http://graphml.graphdrawing.org/xmlns\n");
        out.push_str("  http://graphml.graphdrawing.org/xmlns/1.0/graphml.xsd\">\n");
        out.push_str("  <key id=\"d0\" for=\"node\" attr.name=\"label\" attr.type=\"string\"/>\n");
        out.push_str("  <key id=\"d1\" for=\"node\" attr.name=\"x\" attr.type=\"double\"/>\n");
        out.push_str("  <key id=\"d2\" for=\"node\" attr.name=\"y\" attr.type=\"double\"/>\n");
        out.push_str("  <key id=\"d3\" for=\"node\" attr.name=\"width\" attr.type=\"double\"/>\n");
        out.push_str("  <key id=\"d4\" for=\"node\" attr.name=\"height\" attr.type=\"double\"/>\n");
        out.push_str("  <key id=\"d5\" for=\"node\" attr.name=\"fill\" attr.type=\"string\"/>\n");
        out.push_str("  <key id=\"d6\" for=\"edge\" attr.name=\"label\" attr.type=\"string\"/>\n");
        out.push_str("  <key id=\"d7\" for=\"edge\" attr.name=\"stroke\" attr.type=\"string\"/>\n");
        out.push_str(&format!("  <graph id=\"{}\" edgedefault=\"undirected\">\n", Self::xml_escape(&self.name)));

        // Nodes
        for node in &self.nodes {
            out.push_str("    <node id=\"");
            out.push_str(&Self::xml_escape(&node.id));
            out.push_str("\">\n");
            out.push_str("      <data key=\"d0\">");
            out.push_str(&Self::xml_escape(&node.label));
            out.push_str("</data>\n");
            out.push_str("      <data key=\"d1\">");
            out.push_str(&format!("{:.2}", node.x));
            out.push_str("</data>\n");
            out.push_str("      <data key=\"d2\">");
            out.push_str(&format!("{:.2}", node.y));
            out.push_str("</data>\n");
            out.push_str("      <data key=\"d3\">");
            out.push_str(&format!("{:.2}", node.width));
            out.push_str("</data>\n");
            out.push_str("      <data key=\"d4\">");
            out.push_str(&format!("{:.2}", node.height));
            out.push_str("</data>\n");
            out.push_str("      <data key=\"d5\">");
            out.push_str(&Self::xml_escape(&node.color));
            out.push_str("</data>\n");
            out.push_str("    </node>\n");
        }

        // Edges
        for edge in &self.edges {
            out.push_str("    <edge id=\"");
            out.push_str(&Self::xml_escape(&edge.id));
            out.push_str("\" source=\"");
            out.push_str(&Self::xml_escape(&edge.source));
            out.push_str("\" target=\"");
            out.push_str(&Self::xml_escape(&edge.target));
            out.push_str("\">\n");
            out.push_str("      <data key=\"d6\">");
            out.push_str(&Self::xml_escape(&edge.label));
            out.push_str("</data>\n");
            out.push_str("      <data key=\"d7\">");
            out.push_str(&Self::xml_escape(&edge.color));
            out.push_str("</data>\n");
            out.push_str("    </edge>\n");
        }

        out.push_str("  </graph>\n");
        out.push_str("</graphml>\n");
        out
    }

    /// Export as .kgraph binary format (Kopi native).
    ///
    /// Format:
    ///   Magic: "KGPH" (4 bytes)
    ///   Version: u32 = 1 (4 bytes)
    ///   Name length: u32, then name bytes (UTF-8)
    ///   Node count: u32
    ///   For each node:
    ///     id length: u32, id bytes
    ///     label length: u32, label bytes
    ///     x: f64 (8 bytes, little-endian)
    ///     y: f64 (8 bytes)
    ///     width: f64 (8 bytes)
    ///     height: f64 (8 bytes)
    ///     color length: u32, color bytes
    ///   Edge count: u32
    ///   For each edge:
    ///     id length: u32, id bytes
    ///     source length: u32, source bytes
    ///     target length: u32, target bytes
    ///     label length: u32, label bytes
    ///     color length: u32, color bytes
    pub fn to_kgraph(&self) -> Vec<u8> {
        let mut out = Vec::new();

        // Magic + version
        out.extend_from_slice(b"KGPH");
        out.extend_from_slice(&1u32.to_le_bytes());

        // Name
        let name_bytes = self.name.as_bytes();
        out.extend_from_slice(&(name_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(name_bytes);

        // Nodes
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

        // Edges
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

/// Parse a .kgraph binary file back into a Graph.
pub fn from_kgraph(data: &[u8]) -> Result<Graph, String> {
    if data.len() < 8 {
        return Err("File terlalu pendek untuk .kgraph".to_string());
    }

    let magic = &data[0..4];
    if magic != b"KGPH" {
        return Err("Bukan file .kgraph yang valid".to_string());
    }

    let version = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    if version != 1 {
        return Err(format!("Versi .kgraph tidak didukung: {}", version));
    }

    let mut pos = 8;

    // Name
    let name_len = u32::from_le_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3]]) as usize;
    pos += 4;
    let name = String::from_utf8(data[pos..pos+name_len].to_vec())
        .map_err(|e| format!("Nama tidak valid: {}", e))?;
    pos += name_len;

    let mut graph = Graph::new(&name);

    // Nodes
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
        let color = String::from_utf8(data[pos..pos+color_len].to_vec())
            .map_err(|e| format!("Warna tidak valid: {}", e))?;
        pos += color_len;

        graph.nodes.push(GraphNode {
            id, label, x, y, width, height, color,
        });
    }

    // Edges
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
        let color = String::from_utf8(data[pos..pos+color_len].to_vec())
            .map_err(|e| format!("Warna tidak valid: {}", e))?;
        pos += color_len;

        graph.edges.push(GraphEdge {
            id, source, target, label, color,
        });
    }

    Ok(graph)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_graphml_export() {
        let mut g = Graph::new("test");
        g.add_node("n1", "Node 1", 10.0, 20.0);
        g.add_node("n2", "Node 2", 30.0, 40.0);
        g.add_edge("e1", "n1", "n2", "edge 1-2");

        let xml = g.to_graphml();
        assert!(xml.contains("<graphml"));
        assert!(xml.contains("Node 1"));
        assert!(xml.contains("edge 1-2"));
        assert!(xml.contains("</graphml>"));
    }

    #[test]
    fn test_kgraph_roundtrip() {
        let mut g = Graph::new("test");
        g.add_node("n1", "Node 1", 10.0, 20.0);
        g.add_node("n2", "Node 2", 30.0, 40.0);
        g.add_edge("e1", "n1", "n2", "edge 1-2");

        let bytes = g.to_kgraph();
        let g2 = from_kgraph(&bytes).unwrap();
        assert_eq!(g2.name, "test");
        assert_eq!(g2.nodes.len(), 2);
        assert_eq!(g2.edges.len(), 1);
        assert_eq!(g2.nodes[0].id, "n1");
        assert_eq!(g2.nodes[0].label, "Node 1");
        assert_eq!(g2.nodes[0].x, 10.0);
        assert_eq!(g2.nodes[0].y, 20.0);
    }
}
