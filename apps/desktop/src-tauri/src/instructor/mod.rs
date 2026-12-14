//! Instructor mode: writing exams, hosting them, and results.

pub mod canvas;
pub mod accommodations;
pub mod coderun;
pub mod grading;
pub mod hosting;
pub mod library;
pub mod stats;

pub use grading::Grading;
pub use hosting::Hosting;
