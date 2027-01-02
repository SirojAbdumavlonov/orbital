use super::*;

/// Facts for a project with these files, on a usual small server.
fn found(files: &[(&str, &str)]) -> Found {
    let mut f = Found {
        systemd: true,
        python: Some((3, 12)),
        venv: true,
        user: "deploy".into(),
        mem_available: Some(3000),
        mem_total: Some(4000),
        disk_mb: Some(40_000),
        ..Default::default()
    };
    for (n, t) in files {
        f.names.insert(n.to_string());
        f.files.insert(n.to_string(), t.to_string());
    }
    f
}

fn first(f: &Found) -> Way {
    plan("/srv/x", f, &[]).ways.into_iter().next().expect("a way")
}

#[test]
fn addresses_as_people_paste_them() {
    for (given, want) in [
        ("https://github.com/you/my-shop", "https://github.com/you/my-shop"),
        ("github.com/you/my-shop.git", "https://github.com/you/my-shop.git"),
        (
            "https://github.com/you/my-shop/tree/main/src?tab=readme#x",
            "https://github.com/you/my-shop",
        ),
        ("https://gitlab.com/a/b/shop/-/tree/main", "https://gitlab.com/a/b/shop"),
        ("git@github.com:you/my-shop.git", "git@github.com:you/my-shop.git"),
    ] {
        assert_eq!(clean_url(given).unwrap(), want);
    }
    for bad in [
        "",
        "my-shop",
        "https://github.com",
        "https://token@github.com/you/shop",
        "--upload-pack=touch /x",
        "https://h/a/$(id)",
        "ext::sh -c id",
        "https://github.com/-x/../y",
    ] {
        assert!(clean_url(bad).is_err(), "{bad}");
    }
    let (ssh, page) = ssh_form("https://github.com/you/my-shop").unwrap();
    assert_eq!(ssh, "git@github.com:you/my-shop.git");
    assert_eq!(page.unwrap(), "https://github.com/you/my-shop/settings/keys/new");
    assert!(is_private(
        "fatal: could not read Username for 'https://github.com': terminal prompts disabled"
    ));
    assert!(!is_private("fatal: unable to access: Could not resolve host: github.com"));
}

#[test]
fn names_and_folders_stay_inside() {
    assert_eq!(inside("shop", "apps/web/").unwrap(), "/srv/shop/apps/web");
    assert_eq!(inside("shop", "").unwrap(), "/srv/shop");
    assert_eq!(upload_root("/srv/shop/apps/web"), "/srv/shop");
    assert_eq!(upload_root("/srv/shop"), "/srv/shop");
    assert_eq!(upload_root("/home/a/shop"), "/home/a/shop");
    for bad in ["../etc", "a/../b", "a b", "-x", "$(id)"] {
        assert!(inside("shop", bad).is_err(), "{bad}");
    }
    for bad in ["", "Shop", "a/b", "..", "-a"] {
        assert!(project_dir(bad).is_err(), "{bad}");
    }
}

#[test]
fn recognises_node_projects() {
    let next = found(&[
        (
            "package.json",
            r#"{"scripts":{"build":"next build","start":"next start"},"dependencies":{"next":"16"}}"#,
        ),
        ("package-lock.json", "{}"),
    ]);
    let w = first(&next);
    assert_eq!((w.kind, w.title.as_str(), w.port), (Kind::Service, "Next.js", Some(3000)));
    assert_eq!(
        w.build,
        "PATH=/opt/orbital/node-24/bin:$PATH npm ci\nPATH=/opt/orbital/node-24/bin:$PATH npm run build"
    );
    assert_eq!(w.start, "npx next start -H 127.0.0.1 -p 3000");
    assert_eq!(w.needs[0].id, "node:24");

    let mut exported = next.clone();
    exported
        .files
        .insert("next.config.mjs".into(), "export default { output: 'export' }".into());
    let w = first(&exported);
    assert_eq!((w.kind, w.output.as_str()), (Kind::Pages, "out"));

    // A development server behind `npm start` isn't how it runs for visitors.
    let cra = found(&[(
        "package.json",
        r#"{"scripts":{"start":"react-scripts start","build":"react-scripts build"},"dependencies":{"react-scripts":"5"}}"#,
    )]);
    let w = first(&cra);
    assert_eq!((w.kind, w.output.as_str()), (Kind::Pages, "build"));
    assert!(w.build.contains("npm install"), "no lock file");

    let vite = found(&[(
        "package.json",
        r#"{"scripts":{"dev":"vite","build":"vite build","preview":"vite preview"},"devDependencies":{"vite":"8","vue":"3"}}"#,
    )]);
    let w = first(&vite);
    assert_eq!((w.kind, w.title.as_str(), w.output.as_str()), (Kind::Pages, "Vue", "dist"));

    let bot = found(&[
        ("package.json", r#"{"main":"bot.js","dependencies":{"telegraf":"4"}}"#),
        ("bot.js", ""),
    ]);
    let w = first(&bot);
    assert_eq!((w.start.as_str(), w.port), ("node bot.js", None));

    let broken = found(&[("package.json", "{ nope")]);
    assert!(first(&broken).blocker.is_some());
}

#[test]
fn node_versions_and_package_managers() {
    let with = |pkg: &str, extra: &[(&str, &str)], node: Option<u32>| {
        let mut f = found(extra);
        f.names.insert("package.json".into());
        f.files.insert("package.json".into(), pkg.into());
        f.node = node;
        f.npm = node.is_some();
        first(&f)
    };
    let p = r#"{"scripts":{"start":"node a.js"}}"#;
    assert_eq!(with(p, &[], Some(24)).node, None, "the system's own is new enough");
    assert_eq!(with(p, &[], Some(12)).node, Some(24), "Ubuntu 22.04's isn't");
    assert_eq!(with(p, &[(".nvmrc", "v20.11.0\n")], Some(24)).node, Some(20));
    assert_eq!(with(p, &[(".nvmrc", "lts/*\n")], None).node, Some(24));
    let e = |r: &str| format!(r#"{{"scripts":{{"start":"node a.js"}},"engines":{{"node":"{r}"}}}}"#);
    assert_eq!(with(&e(">=18"), &[], Some(22)).node, None);
    assert_eq!(with(&e("20.x"), &[], None).node, Some(20));
    assert_eq!(with(&e("^20 || ^22"), &[], None).node, Some(22));
    let mut f = found(&[("package.json", p), ("pnpm-lock.yaml", "")]);
    f.pnpm_lock = Some("lockfileVersion: '6.0'".into());
    assert!(first(&f).build.contains("npx --yes pnpm@8 install --frozen-lockfile"));
    let evil = r#"{"packageManager":"pnpm@1; id","scripts":{"start":"node a.js"}}"#;
    let w = with(evil, &[("pnpm-lock.yaml", "")], None);
    assert!(!w.build.contains("id"), "{}", w.build);
}

#[test]
fn recognises_python_projects() {
    let mut api = found(&[("requirements.txt", "fastapi==0.115\n"), ("main.py", "")]);
    api.apps = vec!["./main.py:3:app = FastAPI(".into()];
    api.ports.insert(8000);
    let w = first(&api);
    assert_eq!((w.title.as_str(), w.port), ("FastAPI", Some(8001)), "8000 is taken");
    assert_eq!(w.start, ".venv/bin/uvicorn main:app --host 127.0.0.1 --port 8001");
    assert!(w.build.contains("pip install uvicorn"));

    let mut dj = found(&[("requirements.txt", "Django>=5\n"), ("manage.py", "")]);
    dj.wsgi = vec!["shop/wsgi.py".into()];
    dj.static_root = true;
    let w = first(&dj);
    assert_eq!(w.start, ".venv/bin/gunicorn shop.wsgi:application -b 127.0.0.1:8000");
    assert!(w.build.ends_with("manage.py collectstatic --noinput"));
    assert!(w.warnings.iter().any(|x| x.contains("ALLOWED_HOSTS")));

    let bot = found(&[("requirements.txt", "aiogram==3.4\n"), ("bot.py", "")]);
    let w = first(&bot);
    assert_eq!(
        (w.title.as_str(), w.start.as_str(), w.port),
        ("Python bot", ".venv/bin/python bot.py", None)
    );

    let mut old = found(&[("pyproject.toml", "[project]\nrequires-python = \">=3.13\"\n"), ("main.py", "")]);
    old.venv = false;
    let w = first(&old);
    assert!(w.blocker.unwrap().contains("3.13"));
    assert_eq!(w.needs[0].id, "python");

    // A file name from the project can't smuggle anything into a command.
    let mut evil = found(&[("requirements.txt", "flask\n")]);
    evil.apps = vec!["./a b;id.py:1:app = Flask(".into()];
    assert!(!first(&evil).start.contains("id"));
}

#[test]
fn docker_pages_and_folders() {
    let d = found(&[
        ("Dockerfile", "FROM node\nEXPOSE 8080/tcp\nCMD x\n"),
        ("package.json", r#"{"scripts":{"start":"node a.js"}}"#),
    ]);
    let p = plan("/srv/x", &d, &[]);
    assert_eq!(p.ways.iter().map(|w| w.kind).collect::<Vec<_>>(), [Kind::Docker, Kind::Service]);
    assert_eq!((p.ways[0].inner_port, p.ways[0].needs[0].id.as_str()), (Some(8080), "docker"));

    // Only a database for development: the project itself comes first.
    let dev = found(&[
        (
            "docker-compose.yml",
            "services:\n  db:\n    image: postgres\n    ports:\n      - \"5432:5432\"\n",
        ),
        ("package.json", r#"{"scripts":{"start":"node a.js"}}"#),
    ]);
    let p = plan("/srv/x", &dev, &[]);
    assert_eq!(p.ways.iter().map(|w| w.kind).collect::<Vec<_>>(), [Kind::Service, Kind::Compose]);
    assert!(p.ways[1].warnings[0].contains("127.0.0.1"));

    let page = found(&[("index.html", "<h1>hi</h1>")]);
    assert_eq!((first(&page).kind, first(&page).output), (Kind::Pages, ".".to_string()));

    let mut mono = found(&[("README.md", "")]);
    mono.subs = vec![
        "web/package.json".into(),
        "web/index.html".into(),
        "api/requirements.txt".into(),
        "a b/index.html".into(),
    ];
    let p = plan("/srv/x", &mono, &[]);
    assert!(p.ways.is_empty());
    assert_eq!(p.folders, ["web", "api"]);
    assert!(unknown_reason(&found(&[("go.mod", "")])).contains("Go"));
}

#[test]
fn settings_come_from_examples_code_and_this_computer() {
    let mut f = found(&[
        (
            ".env.example",
            "# keys\nDATABASE_URL=\"postgres://localhost/shop\" # local\nexport API_KEY=\nPORT=3000\n",
        ),
        ("index.html", ""),
    ]);
    f.env_names = vec!["API_KEY".into(), "NODE_ENV".into(), "STRIPE_SECRET".into()];
    let p = plan("/srv/x", &f, &[("API_KEY".into(), "abc".into())]);
    let s: Vec<_> = p
        .settings
        .iter()
        .map(|s| (s.name.as_str(), s.example.as_str(), s.value.as_str()))
        .collect();
    assert_eq!(
        s,
        [
            ("DATABASE_URL", "postgres://localhost/shop", ""),
            ("API_KEY", "", "abc"),
            ("STRIPE_SECRET", "", "")
        ]
    );
}

#[test]
fn env_files_are_read_the_same_by_a_shell() {
    let env: Vec<(String, String)> = [("A", "plain-1"), ("B", "sp ace $HOME \"q\" #x"), ("C", "it's"), ("D", "")]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let text = render_env(&env).unwrap();
    assert_eq!(parse_env(&text), env);
    let o = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("{text}\nprintf '%s|%s|%s|%s' \"$A\" \"$B\" \"$C\" \"$D\""))
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout), "plain-1|sp ace $HOME \"q\" #x|it's|");
    for bad in [("A B", "x"), ("A", "two\nlines"), ("A", "it's $5")] {
        assert!(render_env(&[(bad.0.into(), bad.1.into())]).is_err());
    }
    assert!(skip_local(".env") && skip_local(".env.local") && skip_local("node_modules"));
    assert!(!skip_local(".env.example") && !skip_local("src"));
}

#[test]
fn short_memory_offers_swap() {
    let mut f = found(&[("package.json", r#"{"scripts":{"start":"node a.js"}}"#)]);
    assert_eq!(plan("/srv/x", &f, &[]).swap_mb, None);
    f.mem_available = Some(500);
    f.mem_total = Some(960);
    let p = plan("/srv/x", &f, &[]);
    assert_eq!((p.swap_mb, p.memory_mb), (Some(2048), Some(500)));
    f.disk_mb = Some(3000);
    assert_eq!(plan("/srv/x", &f, &[]).swap_mb, None, "no room for it");
}

#[test]
fn start_is_checked() {
    let s = StartSpec {
        name: "shop".into(),
        sub: String::new(),
        kind: Kind::Service,
        build: "npm ci".into(),
        start: "npm run start".into(),
        port: Some(3000),
        inner_port: None,
        output: String::new(),
        node: Some(24),
        needs: vec!["node:24".into(), "python".into()],
        swap_mb: None,
        env: vec![],
        branch: Some("main".into()),
        local_folder: None,
    };
    assert_eq!(validate(&s).unwrap().1, [Install::Node(24), Install::Python]);
    let env = service_env(&s, "/srv/shop");
    assert!(env[0].1.starts_with("/opt/orbital/node-24/bin:/usr/local/sbin"));
    assert!(env.contains(&("PORT".into(), "3000".into())));
    for bad in [
        StartSpec {
            start: " ".into(),
            ..s.clone()
        },
        StartSpec {
            port: Some(80),
            ..s.clone()
        },
        StartSpec {
            needs: vec!["node:24; id".into()],
            ..s.clone()
        },
        StartSpec {
            name: "../x".into(),
            ..s.clone()
        },
        StartSpec {
            kind: Kind::Pages,
            output: "../..".into(),
            ..s.clone()
        },
        StartSpec {
            kind: Kind::Docker,
            inner_port: None,
            ..s.clone()
        },
    ] {
        assert!(validate(&bad).is_err(), "{bad:?}");
    }
}

#[test]
fn reads_how_the_start_went() {
    let c = parse_check("@@state active\n@@restarts 0\n@@listen 127.0.0.1:8001\n@@http 8001 000\n@@listen *:3100\n@@http 3100 200\n@@log\nready\n@@state failed\n");
    assert!(c.active, "nothing in the log counts");
    assert_eq!(c.main_port(Some(3000)), Some((3100, true, Some(200))));
    assert_eq!(c.main_port(Some(8001)), Some((8001, false, None)));
    assert!(
        !parse_check("@@state active\n@@restarts 4\n@@log\n").active,
        "only between two crashes"
    );
}

#[test]
fn scripts_are_valid_sh() {
    for s in [
        prepare_script("shop", "deploy").unwrap(),
        clone_script("shop", "https://github.com/a/b", Some("main"), true).unwrap(),
        key_script("shop").unwrap(),
        read_script("/srv/shop").unwrap(),
        write_env_script("/srv/shop").unwrap(),
        node_script(24),
        packages_script("git", "git"),
        service_check_script("shop.service", true).unwrap(),
        compose_check_script("/srv/shop", Kind::Docker).unwrap(),
        find_pages_script("/srv/shop", "dist").unwrap(),
    ] {
        let o = std::process::Command::new("sh").arg("-n").arg("-c").arg(&s).output().unwrap();
        assert!(o.status.success(), "{s}\n{}", String::from_utf8_lossy(&o.stderr));
    }
}
