use std::{
    fs::File,
    io::{Seek, SeekFrom},
    path::{Path, PathBuf},
};

use ashpd::{
    Error, PortalError,
    desktop::{
        ResponseError,
        print::{PageSetup, PrintProxy, Settings},
    },
};
use eframe::egui;

use crate::{
    loaders::{Job, LoadResult},
    name,
};

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Submitted,
    Cancelled,
}

#[derive(Default)]
pub struct Printing {
    pending: Option<(String, Job<Outcome>)>,
    finished: Option<(String, LoadResult<Outcome>)>,
}

impl Printing {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn pdf(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.start(ctx, name(&path), move |_| open_pdf(&path));
    }

    pub fn snapshot(&mut self, ctx: &egui::Context, label: String, image: image::RgbImage) {
        self.start(ctx, label, move |setup| {
            crate::print_page::open(&image, setup)
        });
    }

    pub fn picture(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.start(ctx, name(&path), move |setup| {
            let (image, _) = if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
            {
                crate::loaders::svg(&path)?
            } else {
                crate::loaders::image(&path)?
            };
            let rgb = image
                .pixels
                .iter()
                .flat_map(|pixel| {
                    // egui colors have premultiplied components; composite on white.
                    let [r, g, b, a] = pixel.to_array();
                    [r, g, b].map(|channel| channel.saturating_add(255 - a))
                })
                .collect();
            let page = image::RgbImage::from_raw(image.width() as u32, image.height() as u32, rgb)
                .ok_or("Could not prepare the image for printing.")?;
            crate::print_page::open(&page, setup)
        });
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        label: String,
        open: impl FnOnce(&PageSetup) -> LoadResult<File> + Send + 'static,
    ) {
        if self.busy() {
            return;
        }
        self.finished = None;
        let title = format!("Print {label}");
        self.pending = Some((
            label,
            Job::spawn(ctx, move || pollster::block_on(print(&title, open))),
        ));
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if let Some((label, job)) = &self.pending
            && let Some(result) = job.poll()
        {
            self.finished = Some((label.clone(), result));
            self.pending = None;
        }
        if let Some((label, _)) = &self.pending {
            egui::TopBottomPanel::bottom("print-status").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("Waiting for the print system: {label}"));
                });
            });
        } else if let Some((label, result)) = &self.finished {
            let dismiss = egui::TopBottomPanel::bottom("print-status")
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let dismiss = ui.button("Dismiss").clicked();
                        match result {
                            Ok(Outcome::Submitted) => {
                                ui.label(format!("Print job submitted: {label}"))
                            }
                            Ok(Outcome::Cancelled) => {
                                ui.label(format!("Printing cancelled: {label}"))
                            }
                            Err(error) => ui.colored_label(
                                ui.visuals().error_fg_color,
                                format!("Could not print {label}: {error}"),
                            ),
                        };
                        dismiss
                    })
                    .inner
                })
                .inner;
            if dismiss {
                self.finished = None;
            }
        }
    }
}

fn open_pdf(path: &Path) -> LoadResult<File> {
    File::open(path).map_err(|error| format!("Could not open the PDF: {error}"))
}

async fn print(
    title: &str,
    open: impl FnOnce(&PageSetup) -> LoadResult<File>,
) -> LoadResult<Outcome> {
    let proxy = PrintProxy::new()
        .await
        .map_err(|error| format!("The desktop print portal is unavailable: {error}"))?;
    print_with(
        async || {
            // ashpd 0.11.1 exposes the token as a field (not a method).
            let response = proxy
                .prepare_print(
                    None,
                    title,
                    Settings::default(),
                    PageSetup::default(),
                    None,
                    true,
                )
                .await?
                .response()?;
            Ok((response.token, response.page_setup))
        },
        open,
        async |token, file| {
            proxy
                .print(None, title, &file, Some(token), true)
                .await?
                .response()
        },
    )
    .await
}

async fn print_with(
    prepare: impl AsyncFnOnce() -> ashpd::Result<(u32, PageSetup)>,
    open: impl FnOnce(&PageSetup) -> LoadResult<File>,
    submit: impl AsyncFnOnce(u32, File) -> ashpd::Result<()>,
) -> LoadResult<Outcome> {
    let (token, setup) = match prepare().await {
        Ok(prepared) => prepared,
        Err(error) => return portal_error("The print dialog failed", error),
    };
    let mut file = open(&setup)?;
    file.seek(SeekFrom::Start(0))
        .map_err(|error| format!("Could not rewind the PDF: {error}"))?;
    match submit(token, file).await {
        Ok(()) => Ok(Outcome::Submitted),
        Err(error) => portal_error("The print request failed", error),
    }
}

fn portal_error(stage: &str, error: Error) -> LoadResult<Outcome> {
    match error {
        Error::Response(ResponseError::Cancelled) | Error::Portal(PortalError::Cancelled(_)) => {
            Ok(Outcome::Cancelled)
        }
        _ => Err(format!("{stage}: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use super::*;

    #[test]
    fn cancel_does_not_open_or_submit_a_file() {
        let result = pollster::block_on(print_with(
            async || Err(ResponseError::Cancelled.into()),
            |_| panic!("cancelled dialog must not open the file"),
            async |_, _| panic!("cancelled dialog must not submit the file"),
        ));
        assert_eq!(result, Ok(Outcome::Cancelled));
    }

    #[test]
    fn failed_prepare_does_not_submit_and_is_not_reported_as_cancelled() {
        let result = pollster::block_on(print_with(
            async || Err(ResponseError::Other.into()),
            |_| panic!("failed dialog must not open the file"),
            async |_, _| panic!("failed dialog must not submit the file"),
        ));
        assert!(result.unwrap_err().starts_with("The print dialog failed"));
    }

    #[test]
    fn approved_job_submits_original_bytes_from_a_rewound_read_only_file() {
        let bytes = b"%PDF-1.4\noriginal PDF content";
        let source = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(source.path(), bytes).unwrap();
        let result = pollster::block_on(print_with(
            async || Ok((42, PageSetup::default())),
            |_| {
                let mut file = open_pdf(source.path()).unwrap();
                file.seek(SeekFrom::End(0)).unwrap();
                Ok(file)
            },
            async |token, mut file| {
                assert_eq!(token, 42);
                assert_eq!(file.stream_position().unwrap(), 0);
                let mut received = Vec::new();
                file.read_to_end(&mut received).unwrap();
                assert_eq!(received, bytes);
                assert!(file.write_all(b"must fail").is_err());
                Ok(())
            },
        ));
        assert_eq!(result, Ok(Outcome::Submitted));
    }

    #[test]
    fn status_follows_the_submission_response() {
        for (error, cancelled) in [
            (ResponseError::Cancelled, true),
            (ResponseError::Other, false),
        ] {
            let source = tempfile::NamedTempFile::new().unwrap();
            let result = pollster::block_on(print_with(
                async || Ok((42, PageSetup::default())),
                |_| open_pdf(source.path()),
                async |_, _| Err(error.into()),
            ));
            if cancelled {
                assert_eq!(result, Ok(Outcome::Cancelled));
            } else {
                assert!(result.unwrap_err().starts_with("The print request failed"));
            }
        }
    }
}
