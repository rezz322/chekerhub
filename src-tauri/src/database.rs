use sqlx::{sqlite::SqlitePoolOptions, SqlitePool};
use anyhow::Result;
use std::fs;
use std::path::PathBuf;

pub struct Db {
    pub pool: SqlitePool,
}

impl Db {
    pub async fn init(app_dir: PathBuf) -> Result<Self> {
        if !app_dir.exists() {
            fs::create_dir_all(&app_dir)?;
        }
        
        let db_path = app_dir.join("checker.db");
        let db_url = format!("sqlite:{}", db_path.to_str().unwrap());
        
        // Ensure file exists for sqlx
        if !db_path.exists() {
            fs::File::create(&db_path)?;
        }

        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect(&db_url)
            .await?;

        // Run initial migrations
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS sites (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                url TEXT NOT NULL,
                login_url TEXT NOT NULL,
                selectors TEXT NOT NULL,
                captcha_config TEXT NOT NULL,
                login_pattern TEXT
            );
            CREATE TABLE IF NOT EXISTS accounts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                site_id INTEGER NOT NULL,
                name TEXT NOT NULL,
                file_path TEXT NOT NULL,
                delimiter TEXT NOT NULL,
                mapping TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                site_id INTEGER NOT NULL,
                account_id INTEGER NOT NULL,
                login TEXT NOT NULL,
                password TEXT NOT NULL,
                status TEXT NOT NULL,
                extracted_data TEXT NOT NULL,
                timestamp INTEGER NOT NULL
            );"
        )
        .execute(&pool)
        .await?;

        // Handle migrations for existing databases
        let _ = sqlx::query("ALTER TABLE sites ADD COLUMN login_pattern TEXT").execute(&pool).await;
        let _ = sqlx::query("ALTER TABLE history ADD COLUMN password TEXT NOT NULL DEFAULT ''").execute(&pool).await;
        let _ = sqlx::query("ALTER TABLE sites ADD COLUMN check_mode TEXT NOT NULL DEFAULT 'ai'").execute(&pool).await;
        let _ = sqlx::query("ALTER TABLE sites ADD COLUMN check_logic TEXT").execute(&pool).await;

        Ok(Self { pool })
    }

    pub async fn get_all_sites(&self) -> Result<Vec<crate::models::SiteProfile>> {
        let sites = sqlx::query_as::<_, crate::models::SiteProfile>("SELECT * FROM sites")
            .fetch_all(&self.pool)
            .await?;
        Ok(sites)
    }

    pub async fn upsert_site(&self, site: crate::models::SiteProfile) -> Result<()> {
        // Try to update by URL (domain part)
        let domain = site.url.replace("https://", "").replace("http://", "").split('/').next().unwrap_or("").to_string();
        
        let existing = sqlx::query("SELECT id FROM sites WHERE url LIKE ?")
            .bind(format!("%{}%", domain))
            .fetch_optional(&self.pool)
            .await?;

        if let Some(row) = existing {
            let id: i64 = sqlx::Row::get(&row, 0);
            sqlx::query("UPDATE sites SET name = ?, login_url = ?, selectors = ?, captcha_config = ?, login_pattern = ?, check_mode = ?, check_logic = ? WHERE id = ?")
                .bind(&site.name)
                .bind(&site.login_url)
                .bind(&site.selectors)
                .bind(&site.captcha_config)
                .bind(&site.login_pattern)
                .bind(&site.check_mode)
                .bind(&site.check_logic)
                .bind(id)
                .execute(&self.pool)
                .await?;
        } else {
            sqlx::query("INSERT INTO sites (name, url, login_url, selectors, captcha_config, login_pattern, check_mode, check_logic) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
                .bind(&site.name)
                .bind(&site.url)
                .bind(&site.login_url)
                .bind(&site.selectors)
                .bind(&site.captcha_config)
                .bind(&site.login_pattern)
                .bind(&site.check_mode)
                .bind(&site.check_logic)
                .execute(&self.pool)
                .await?;
        }
        Ok(())
    }
}
