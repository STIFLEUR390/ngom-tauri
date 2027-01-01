use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::error::{ApiError, ApiResult};
use crate::platform;
use crate::storage::{self, StoragePaths};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SocialPostPack {
    pub episode_id: String,
    pub episode_number: i64,
    pub total_episodes: i64,
    pub episode_title: String,
    pub platform_id: String,
    pub platform_slug: String,
    pub platform_name: String,
    pub title: String,
    pub description: String,
    pub hashtags: Vec<String>,
    pub formatted_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RenderedPartInfo {
    pub episode_id: String,
    pub episode_number: i64,
    pub episode_title: String,
    pub platform_id: String,
    pub platform_slug: String,
    pub platform_name: String,
    pub video_path: String,
    pub file_size_bytes: u64,
    pub social_pack: SocialPostPack,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CustomSocialOverride {
    pub key: String,
    pub text: String,
}

fn slugify_tag(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else {
            match ch {
                'à' | 'â' | 'ä' => out.push('a'),
                'é' | 'è' | 'ê' | 'ë' => out.push('e'),
                'î' | 'ï' => out.push('i'),
                'ô' | 'ö' => out.push('o'),
                'ù' | 'û' | 'ü' => out.push('u'),
                'ç' => out.push('c'),
                _ => {}
            }
        }
    }
    out
}

fn format_social_text(
    platform_name: &str,
    episode_number: i64,
    total_episodes: i64,
    title: &str,
    description: &str,
    hashtags: &[String],
) -> String {
    let tags = hashtags.join(" ");
    format!(
        "=== {platform_name} — Partie {episode_number}/{total_episodes} ===\n\nTITRE :\n{title}\n\nDESCRIPTION :\n{description}\n\nHASHTAGS :\n{tags}\n"
    )
}

pub fn build_episode_social_packs(
    connection: &Connection,
    episode_id: &str,
) -> ApiResult<Vec<SocialPostPack>> {
    let (project_id, episode_number, episode_title, episode_summary): (
        String,
        i64,
        String,
        String,
    ) = connection
        .query_row(
            "SELECT project_id, number, title, summary FROM episodes WHERE id = ?1",
            params![episode_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?
        .ok_or_else(|| ApiError::not_found(format!("Épisode '{episode_id}' introuvable")))?;

    let total_episodes: i64 = connection.query_row(
        "SELECT COUNT(*) FROM episodes WHERE project_id = ?1",
        params![project_id],
        |row| row.get(0),
    )?;

    let project = storage::get_project(connection, &project_id)?;
    let platforms = platform::list_platforms(connection)?;

    let mut base_tags = Vec::new();
    let project_tag = slugify_tag(&project.name);
    if project_tag.len() >= 3 {
        base_tags.push(format!("#{project_tag}"));
    }
    let tone_str = project.tone.as_deref().unwrap_or("").trim();
    if !tone_str.is_empty() {
        let tone_tag = slugify_tag(tone_str);
        if tone_tag.len() >= 3 {
            base_tags.push(format!("#{tone_tag}"));
        }
    }
    base_tags.push("#histoire".to_string());
    base_tags.push("#conte".to_string());
    base_tags.push("#storytelling".to_string());

    let summary_clean = if episode_summary.trim().is_empty() {
        project.description.as_deref().unwrap_or("").trim().to_string()
    } else {
        episode_summary.trim().to_string()
    };

    let part_label = if total_episodes > 1 {
        format!("Partie {episode_number}/{total_episodes}")
    } else {
        format!("Épisode {episode_number}")
    };

    let next_cta = if episode_number < total_episodes {
        format!("Partie {} bientôt disponible — abonne-toi pour la suite !", episode_number + 1)
    } else {
        "Fin de l'histoire ! Dis-nous en commentaire ce que tu en as pensé.".to_string()
    };

    let mut packs = Vec::new();
    for p in platforms {
        let slug = p.slug.to_lowercase();
        let (title, description, mut extra_tags): (String, String, Vec<String>) =
            if slug.contains("tiktok") {
            (
                format!("{} — {part_label} : {episode_title}", project.name),
                format!("{summary_clean}\n\n👉 {next_cta}"),
                vec!["#tiktok".into(), "#pourtoi".into(), "#fyp".into(), "#histoirevraie".into()],
            )
        } else if slug.contains("instagram") {
            (
                format!("{episode_title} ({part_label})"),
                format!("✨ {} — {part_label}\n\n{summary_clean}\n\n💾 Enregistre ce Reel et abonne-toi ! {next_cta}", project.name),
                vec!["#reels".into(), "#instagramreels".into(), "#culture".into()],
            )
        } else if slug.contains("facebook") {
            (
                format!("{} | {part_label} : {episode_title}", project.name),
                format!("{summary_clean}\n\n👍 Partage cette vidéo si l'histoire t'a plu ! {next_cta}"),
                vec!["#reels".into(), "#facebookreels".into(), "#conte".into()],
            )
        } else {
            // YouTube Shorts & fallback
            (
                format!("{} — {part_label} : {episode_title} #Shorts", project.name),
                format!("{summary_clean}\n\n🔔 Abonne-toi à la chaîne ! {next_cta}"),
                vec!["#Shorts".into(), "#youtubeshorts".into(), "#storytime".into()],
            )
        };

        let mut hashtags = base_tags.clone();
        for tag in extra_tags.drain(..) {
            if !hashtags.iter().any(|existing| existing.eq_ignore_ascii_case(&tag)) {
                hashtags.push(tag);
            }
        }
        let formatted_text = format_social_text(
            &p.name,
            episode_number,
            total_episodes,
            &title,
            &description,
            &hashtags,
        );
        packs.push(SocialPostPack {
            episode_id: episode_id.to_string(),
            episode_number,
            total_episodes,
            episode_title: episode_title.clone(),
            platform_id: p.id,
            platform_slug: p.slug,
            platform_name: p.name,
            title,
            description,
            hashtags,
            formatted_text,
        });
    }

    Ok(packs)
}

pub fn list_project_rendered_parts(
    connection: &Connection,
    paths: &StoragePaths,
    project_id: &str,
) -> ApiResult<Vec<RenderedPartInfo>> {
    storage::get_project(connection, project_id)?;
    let platforms = platform::list_platforms(connection)?;

    let mut stmt = connection.prepare(
        "SELECT id, number, title FROM episodes WHERE project_id = ?1 ORDER BY number ASC",
    )?;
    let episodes: Vec<(String, i64, String)> = stmt
        .query_map(params![project_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let out_dir = paths.project_dir(project_id).join("out");
    let mut parts = Vec::new();
    for (episode_id, episode_number, episode_title) in episodes {
        let packs = build_episode_social_packs(connection, &episode_id)?;
        for p in &platforms {
            let candidate = out_dir.join(format!("{episode_number:02}-{}.mp4", p.slug));
            if candidate.is_file() {
                let file_size_bytes = fs::metadata(&candidate).map(|m| m.len()).unwrap_or(0);
                let social_pack = packs
                    .iter()
                    .find(|pack| pack.platform_id == p.id)
                    .cloned()
                    .unwrap_or_else(|| packs[0].clone());
                parts.push(RenderedPartInfo {
                    episode_id: episode_id.clone(),
                    episode_number,
                    episode_title: episode_title.clone(),
                    platform_id: p.id.clone(),
                    platform_slug: p.slug.clone(),
                    platform_name: p.name.clone(),
                    video_path: candidate.to_string_lossy().to_string(),
                    file_size_bytes,
                    social_pack,
                });
            }
        }
    }

    Ok(parts)
}

pub fn export_project_renders_zip(
    connection: &Connection,
    paths: &StoragePaths,
    project_id: &str,
    destination: &str,
    custom_texts: Option<Vec<CustomSocialOverride>>,
) -> ApiResult<String> {
    let parts = list_project_rendered_parts(connection, paths, project_id)?;
    if parts.is_empty() {
        return Err(ApiError::validation(
            "Aucune vidéo rendue trouvée pour ce projet. Lancez d'abord le rendu MP4.",
        ));
    }

    let destination = destination.trim();
    if destination.is_empty() {
        return Err(ApiError::validation("Le chemin de destination est vide"));
    }
    let dest_path = PathBuf::from(destination);
    if let Some(parent) = dest_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let overrides = custom_texts.unwrap_or_default();
    let file = File::create(&dest_path)?;
    let mut zip = ZipWriter::new(file);
    let mut summary_md = String::from("# Pack Vidéos & Textes Réseaux Sociaux\n\n");

    for part in &parts {
        let video_name = format!(
            "videos/partie-{:02}-{}.mp4",
            part.episode_number, part.platform_slug
        );
        zip.start_file(&video_name, SimpleFileOptions::default())?;
        let mut video_file = File::open(&part.video_path)?;
        std::io::copy(&mut video_file, &mut zip)?;

        let override_key = format!("{}:{}", part.episode_id, part.platform_id);
        let text_body = overrides
            .iter()
            .find(|o| o.key == override_key)
            .map(|o| o.text.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&part.social_pack.formatted_text);

        let text_name = format!(
            "reseaux-sociaux/partie-{:02}-{}.txt",
            part.episode_number, part.platform_slug
        );
        zip.start_file(&text_name, SimpleFileOptions::default())?;
        zip.write_all(text_body.as_bytes())?;

        summary_md.push_str(&format!(
            "## Partie {} — {} ({})\n\n```text\n{}\n```\n\n",
            part.episode_number, part.episode_title, part.platform_name, text_body
        ));
    }

    zip.start_file(
        "TOUTES_LES_PARTIES_RESEAUX_SOCIAUX.md",
        SimpleFileOptions::default(),
    )?;
    zip.write_all(summary_md.as_bytes())?;
    zip.finish()?;

    Ok(dest_path.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_database;
    use crate::models::CreateProjectInput;
    use crate::storage::{create_project, delete_project, get_project};
    use std::io::Read;
    use tempfile::tempdir;
    use zip::ZipArchive;

    #[test]
    fn builds_social_packs_for_all_platforms_and_exports_zip_and_cleans_up() {
        let dir = tempdir().unwrap();
        let paths = StoragePaths::new(dir.path().join("app-data"));
        let connection = open_database(&paths.db_path).unwrap();

        let project = create_project(
            &connection,
            &paths,
            CreateProjectInput {
                name: "Le Secret de Bendem".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let ts = chrono::Utc::now().to_rfc3339();
        connection
            .execute(
                "INSERT INTO episodes (id, project_id, number, title, summary, created_at, updated_at)
                 VALUES ('ep-1', ?1, 1, 'La Rivière Sacrée', 'Le voyage commence au bord du fleuve.', ?2, ?2)",
                params![project.id, ts],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO episodes (id, project_id, number, title, summary, created_at, updated_at)
                 VALUES ('ep-2', ?1, 2, 'Le Pacte', 'La suite du conte.', ?2, ?2)",
                params![project.id, ts],
            )
            .unwrap();

        let packs = build_episode_social_packs(&connection, "ep-1").unwrap();
        assert_eq!(packs.len(), 4);
        assert!(packs.iter().any(|p| p.platform_id == "platform-tiktok"));
        assert!(packs.iter().any(|p| p.platform_id == "platform-instagram-reels"));
        assert!(packs.iter().any(|p| p.platform_id == "platform-facebook-reels"));
        assert!(packs.iter().any(|p| p.platform_id == "platform-youtube-shorts"));
        for pack in &packs {
            assert_eq!(pack.episode_number, 1);
            assert_eq!(pack.total_episodes, 2);
            assert!(!pack.title.is_empty());
            assert!(!pack.description.is_empty());
            assert!(!pack.hashtags.is_empty());
            assert!(pack.formatted_text.contains("TITRE :"));
            assert!(pack.formatted_text.contains("DESCRIPTION :"));
            assert!(pack.formatted_text.contains("HASHTAGS :"));
        }

        // Create rendered MP4s and corresponding assets + job row
        let out_dir = paths.project_dir(&project.id).join("out");
        fs::create_dir_all(&out_dir).unwrap();
        fs::write(out_dir.join("01-tiktok.mp4"), b"dummy-mp4-ep1").unwrap();
        fs::write(out_dir.join("02-youtube-shorts.mp4"), b"dummy-mp4-ep2").unwrap();

        connection
            .execute(
                "INSERT INTO assets (id, project_id, episode_id, kind, relative_path, mime_type, created_at, updated_at)
                 VALUES ('asset-mp4-1', ?1, 'ep-1', 'render_mp4', 'out/01-tiktok.mp4', 'video/mp4', ?2, ?2)",
                params![project.id, ts],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO assets (id, project_id, episode_id, kind, relative_path, mime_type, created_at, updated_at)
                 VALUES ('asset-mp4-2', ?1, 'ep-2', 'render_mp4', 'out/02-youtube-shorts.mp4', 'video/mp4', ?2, ?2)",
                params![project.id, ts],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO jobs (id, project_id, episode_id, kind, status, progress, payload_json, created_at, updated_at)
                 VALUES ('job-1', ?1, 'ep-1', 'render_episode', 'done', 1.0, '{}', ?2, ?2)",
                params![project.id, ts],
            )
            .unwrap();

        let parts = list_project_rendered_parts(&connection, &paths, &project.id).unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].platform_slug, "tiktok");
        assert_eq!(parts[1].platform_slug, "youtube-shorts");

        let zip_path = dir.path().join("all-renders.zip");
        let zip_str = zip_path.to_string_lossy().to_string();
        let custom_override = "Titre perso TikTok\n\nDescription modifiée\n#bendem #conte";
        export_project_renders_zip(
            &connection,
            &paths,
            &project.id,
            &zip_str,
            Some(vec![CustomSocialOverride {
                key: "ep-1:platform-tiktok".into(),
                text: custom_override.into(),
            }]),
        )
        .unwrap();

        let zip_file = File::open(&zip_path).unwrap();
        let mut archive = ZipArchive::new(zip_file).unwrap();
        assert!(archive.by_name("videos/partie-01-tiktok.mp4").is_ok());
        assert!(archive.by_name("videos/partie-02-youtube-shorts.mp4").is_ok());
        assert!(archive.by_name("reseaux-sociaux/partie-02-youtube-shorts.txt").is_ok());
        assert!(archive.by_name("TOUTES_LES_PARTIES_RESEAUX_SOCIAUX.md").is_ok());

        let mut custom_txt = String::new();
        archive
            .by_name("reseaux-sociaux/partie-01-tiktok.txt")
            .unwrap()
            .read_to_string(&mut custom_txt)
            .unwrap();
        assert_eq!(custom_txt, custom_override);

        // Verify delete_project cleans up residual jobs and project directory
        delete_project(&connection, &paths, &project.id).unwrap();
        assert!(!paths.project_dir(&project.id).exists());
        assert_eq!(get_project(&connection, &project.id).unwrap_err().code, "NOT_FOUND");
        let remaining_jobs: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM jobs WHERE project_id = ?1",
                params![project.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(remaining_jobs, 0);
    }
}

