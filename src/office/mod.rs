//! Documents de la suite Microsoft Office, lus sans Office ni bibliothèque.
//!
//! Chaque format devient un des trois modèles de `model` : un texte qui coule de page en
//! page, une suite de diapositives ou un classeur. Le dessin appartient à l'hôte.
mod bytes;
mod chart;
mod drawing;
mod excel;
mod grid;
pub mod inflate;
pub mod model;
pub mod number;
pub mod ole;
pub mod package;
mod slides;
mod word;
mod xlsb;
pub mod xml;
