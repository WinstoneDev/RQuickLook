//! Graphiques, dessinés d'après les valeurs que le document garde en cache.
use super::drawing::{color, Theme};
use super::model::*;
use super::xml::Node;

const MAX_POINTS: usize = 2000;

pub fn read(root: &Node, theme: &Theme) -> Option<Chart> {
    let chart = root.child("chart")?;
    let area = chart.child("plotArea")?;
    let mut out = Chart {
        palette: theme.accents(),
        legend: chart.child("legend").is_some(),
        ..Default::default()
    };
    if let Some(title) = chart.child("title") {
        out.title = title.child("tx").map(rich).unwrap_or_default();
    }
    for plot in &area.children {
        let kind = match &*plot.name {
            "barChart" | "bar3DChart" => match plot.val("barDir") {
                Some("bar") => ChartKind::Bars,
                _ => ChartKind::Columns,
            },
            "lineChart" | "line3DChart" | "radarChart" | "stockChart" => ChartKind::Lines,
            "areaChart" | "area3DChart" => ChartKind::Area,
            "scatterChart" | "bubbleChart" => ChartKind::Scatter,
            "pieChart" | "pie3DChart" | "ofPieChart" => ChartKind::Pie,
            "doughnutChart" => ChartKind::Ring,
            _ => continue,
        };
        let grouping = plot.val("grouping").unwrap_or_default();
        out.percent |= grouping == "percentStacked";
        out.stacked |= grouping == "stacked" || out.percent;
        for s in plot.all("ser") {
            let properties = s.child("spPr");
            let line = kind == ChartKind::Lines || kind == ChartKind::Scatter;
            let node = match line {
                true => properties.and_then(|p| p.path(&["ln", "solidFill"])),
                false => properties.and_then(|p| p.child("solidFill")),
            };
            let paint = |n: &Node| color(n, theme, 0).map(|c| c.0);
            let points = s.all("dPt").filter_map(|p| {
                let index = p.val("idx")?.parse().ok()?;
                Some((index, paint(p.path(&["spPr", "solidFill"])?)?))
            });
            let values = s.child("val").or_else(|| s.child("yVal"));
            let numbers = |n: Option<&Node>| -> Vec<Option<f64>> {
                let points = n.map(points_of).unwrap_or_default();
                points.iter().map(|v| v.trim().parse().ok()).collect()
            };
            if out.labels.is_empty() {
                out.labels = s.child("cat").map(points_of).unwrap_or_default();
            }
            let series = Series {
                kind,
                name: s
                    .child("tx")
                    .map(|t| points_of(t).concat())
                    .unwrap_or_default(),
                values: numbers(values),
                across: numbers(s.child("xVal")),
                color: node.and_then(paint),
                points: points.collect(),
            };
            if out.title.is_empty() && out.series.is_empty() && chart.child("title").is_some() {
                out.title = series.name.clone();
            }
            out.series.push(series);
        }
    }
    (!out.series.is_empty()).then_some(out)
}

fn rich(node: &Node) -> String {
    match node.child("rich") {
        Some(rich) => {
            let lines: Vec<_> = rich.all("p").map(Node::content).collect();
            lines.join(" ")
        }
        None => points_of(node).concat(),
    }
    .trim()
    .into()
}

/// Valeurs en cache, à leur rang ; vide pour un trou.
fn points_of(node: &Node) -> Vec<String> {
    let caches = ["numCache", "strCache", "numLit", "strLit"];
    let cache = caches.iter().find_map(|c| node.find(c));
    let cache = cache.or_else(|| node.find("multiLvlStrCache")?.child("lvl"));
    let Some(cache) = cache else {
        return node
            .child("v")
            .map(|v| v.text.clone())
            .into_iter()
            .collect();
    };
    let mut out = Vec::new();
    for p in cache.all("pt") {
        let index = p.number("idx").unwrap_or(0.0) as usize;
        if index >= MAX_POINTS {
            break;
        }
        if out.len() <= index {
            out.resize(index + 1, String::new());
        }
        out[index] = p
            .child("v")
            .map(|v| v.text.trim().to_string())
            .unwrap_or_default();
    }
    out
}
