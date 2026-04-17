const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

// --- State Management ---
const AppState = {
    sites: [],
    activeRuns: new Map(), // siteId -> abortController or state
    globalSuccessCount: 0,
    currentView: 'dashboard'
};

const Logger = {
    log: (msg, id = "global") => {
        const time = new Date().toLocaleTimeString();
        console.log(`[${time}] [${id}] ${msg}`);
    }
};

// --- Initialization ---
window.addEventListener('load', async () => {
    Logger.log("Initializing Dashboard Board...");
    await loadSites();
    loadHistory();
    
    // Setup Navigation
    document.querySelectorAll('.nav-item').forEach(item => {
        item.addEventListener('click', () => {
            const view = item.dataset.view;
            switchView(view);
        });
    });

    // Global Listeners
    setupGlobalListeners();

    // Global Action Buttons
    document.getElementById('start-all-btn').addEventListener('click', () => {
        AppState.sites.forEach(s => {
            if (!AppState.activeRuns.has(s.id)) window.startSite(s.id);
        });
    });

    document.getElementById('stop-all-btn').addEventListener('click', () => {
        AppState.sites.forEach(s => {
            if (AppState.activeRuns.has(s.id)) window.stopSite(s.id);
        });
    });
});

async function loadSites() {
    try {
        AppState.sites = await invoke('get_all_sites');
        renderBoard();
    } catch (e) {
        console.error("Failed to load sites", e);
    }
}

function switchView(view) {
    document.querySelectorAll('main > section').forEach(s => s.style.display = 'none');
    document.getElementById(`${view}-view`).style.display = 'block';
    document.querySelectorAll('.nav-item').forEach(n => n.classList.remove('active'));
    document.querySelector(`[data-view="${view}"]`).classList.add('active');
    AppState.currentView = view;
}

// --- Board Rendering ---
function renderBoard() {
    const grid = document.getElementById('sites-grid');
    // Keep the "Add Card" placeholder
    const addCard = document.getElementById('add-card-placeholder');
    grid.innerHTML = '';
    
    AppState.sites.forEach(site => {
        const card = createSiteCard(site);
        grid.appendChild(card);
    });
    
    grid.appendChild(addCard);
}

function createSiteCard(site) {
    const card = document.createElement('div');
    card.className = `site-card ${AppState.activeRuns.has(site.id) ? 'active' : ''}`;
    card.id = `site-card-${site.id}`;

    const isAI = site.check_mode === 'ai';
    const stats = { valid: 0, total: 0, errors: 0 }; // Local session stats

    card.innerHTML = `
        <div class="card-header">
            <div class="site-info">
                <h3>${site.name || 'Project'}</h3>
                <p>${site.url}</p>
            </div>
            <div class="mode-toggle">
                <button class="mode-btn ${isAI ? 'active' : ''}" data-mode="ai">AI</button>
                <button class="mode-btn ${!isAI ? 'active' : ''}" data-mode="manual">Manual</button>
            </div>
        </div>

        <div class="stats-grid">
            <div class="stat-item">
                <div class="stat-label">Valid</div>
                <div class="stat-value success" id="stats-valid-${site.id}">0</div>
            </div>
            <div class="stat-item">
                <div class="stat-label">Errors</div>
                <div class="stat-value error" id="stats-error-${site.id}">0</div>
            </div>
            <div class="stat-item">
                <div class="stat-label">Total</div>
                <div class="stat-value" id="stats-total-${site.id}">0</div>
            </div>
        </div>

        <div class="manual-logic" style="display: ${isAI ? 'none' : 'block'}">
            <label style="font-size: 0.7rem; margin-bottom: 4px; display:block;">Manual Logic (JSON/Script)</label>
            <textarea class="code-field" placeholder='{"action": "GET", "url": "/login"}' id="logic-${site.id}">${site.check_logic || ''}</textarea>
        </div>

        <div class="mini-log" id="log-${site.id}">
            <div style="opacity: 0.3; text-align: center; padding-top: 30px;">Waiting for start...</div>
        </div>

        <div class="site-controls">
            ${AppState.activeRuns.has(site.id) 
                ? `<button class="btn btn-stop" onclick="stopSite(${site.id})">Остановить</button>` 
                : `<button class="btn btn-primary" onclick="startSite(${site.id})">Запустить</button>`
            }
            <button class="btn btn-secondary" style="flex:0; padding: 12px;" title="Settings">
                <svg fill="none" stroke="currentColor" viewBox="0 0 24 24" style="width:18px;height:18px;"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M10.325 4.317c.426-1.756 2.924-1.756 3.35 0a1.724 1.724 0 002.573 1.066c1.543-.94 3.31.826 2.37 2.37a1.724 1.724 0 001.065 2.572c1.756.426 1.756 2.924 0 3.35a1.724 1.724 0 00-1.066 2.573c.94 1.543-.826 3.31-2.37 2.37a1.724 1.724 0 00-2.572 1.065c-.426 1.756-2.924 1.756-3.35 0a1.724 1.724 0 00-2.573-1.066c-1.543.94-3.31-.826-2.37-2.37a1.724 1.724 0 00-1.065-2.572c-1.756-.426-1.756-2.924 0-3.35a1.724 1.724 0 001.066-2.573c-.94-1.543.826-3.31 2.37-2.37a1.724 1.724 0 002.572-1.065z"></path><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 12a3 3 0 11-6 0 3 3 0 016 0z"></path></svg>
            </button>
        </div>
    `;

    // Mode toggle logic
    card.querySelectorAll('.mode-btn').forEach(btn => {
        btn.onclick = async () => {
            const mode = btn.dataset.mode;
            site.check_mode = mode;
            await invoke('save_site_profile', { site });
            renderBoard();
        };
    });

    // Code update logic
    const textarea = card.querySelector('textarea');
    if (textarea) {
        textarea.onchange = async (e) => {
            site.check_logic = e.target.value;
            await invoke('save_site_profile', { site });
        };
    }

    return card;
}

// --- Site Actions ---
window.startSite = async (id) => {
    Logger.log("Starting site run...", id);
    const site = AppState.sites.find(s => s.id === id);
    if (!site) return;

    AppState.activeRuns.set(id, { startTime: Date.now(), results: [] });
    renderBoard();

    // Reset local log
    document.getElementById(`log-${id}`).innerHTML = '';

    try {
        // Trigger backend run for this specific site
        await invoke('run_engine', {
            url: site.url,
            filePath: site.selectors, // Temporarily using selectors field to store account path if needed
            mappings: site.selectors, 
            threads: 5, // Per card threads
            mode: site.check_mode === 'ai' ? 'smart_turbo' : 'manual',
            captchaConfig: site.captcha_config,
            aiConfig: null, 
            resultsPath: null
        });
    } catch (e) {
        Logger.log(`Run failed: ${e}`, id);
        stopSite(id);
    }
};

window.stopSite = (id) => {
    Logger.log("Stopping site run...", id);
    AppState.activeRuns.delete(id);
    renderBoard();
};

// --- Global Actions ---
const { open } = window.__TAURI__.dialog || window.__TAURI__.pluginDialog;

document.getElementById('add-site-btn').addEventListener('click', () => {
    document.getElementById('add-site-modal').style.display = 'flex';
});

document.getElementById('add-card-placeholder').addEventListener('click', () => {
    document.getElementById('add-site-modal').style.display = 'flex';
});

document.getElementById('close-modal-btn').addEventListener('click', () => {
    document.getElementById('add-site-modal').style.display = 'none';
});

document.getElementById('pick-accounts-btn').addEventListener('click', async () => {
    const selected = await open({
        multiple: false,
        filters: [{ name: 'Accounts', extensions: ['txt'] }]
    });
    if (selected) {
        document.getElementById('new-site-accounts').value = Array.isArray(selected) ? selected[0] : selected;
    }
});

document.getElementById('save-new-site-btn').addEventListener('click', async () => {
    const name = document.getElementById('new-site-name').value;
    const url = document.getElementById('new-site-url').value;
    const accounts = document.getElementById('new-site-accounts').value;

    if (!url) return alert("URL is required");

    const newSite = {
        id: 0,
        name: name || url,
        url: url,
        login_url: url,
        selectors: accounts, // Reusing selectors field to store account path for now
        captcha_config: "{}",
        login_pattern: null,
        check_mode: "ai",
        check_logic: ""
    };

    try {
        await invoke('save_site_profile', { site: newSite });
        document.getElementById('add-site-modal').style.display = 'none';
        await loadSites();
    } catch (e) {
        alert("Error saving site: " + e);
    }
});

// --- Events ---
function setupGlobalListeners() {
    listen('check-update', (event) => {
        const result = event.payload;
        // 1. Find the site this result belongs to
        // Note: result.site_id must match. 
        // If it's a new run, we might need to route based on domain if project isn't linked
        
        const card = document.getElementById(`site-card-${result.site_id}`);
        if (!card) return;

        // 2. Update stats
        const validEl = document.getElementById(`stats-valid-${result.site_id}`);
        const totalEl = document.getElementById(`stats-total-${result.site_id}`);
        const errorEl = document.getElementById(`stats-error-${result.site_id}`);

        if (result.status === "Success") {
            validEl.textContent = parseInt(validEl.textContent) + 1;
            AppState.globalSuccessCount++;
            document.getElementById('global-counter').textContent = AppState.globalSuccessCount;
        } else if (result.status.includes("Error") || result.status === "Failed") {
            errorEl.textContent = parseInt(errorEl.textContent) + 1;
        }
        totalEl.textContent = parseInt(totalEl.textContent) + 1;

        // 3. Update Mini Log
        const log = document.getElementById(`log-${result.site_id}`);
        const entry = document.createElement('div');
        entry.className = `log-entry ${result.status === 'Success' ? 'success' : 'fail'}`;
        entry.innerHTML = `
            <span>${result.login}</span>
            <span>${result.status}</span>
        `;
        log.prepend(entry);
        if (log.childNodes.length > 20) log.lastChild.remove();
    });
}

// --- History ---
async function loadHistory() {
    try {
        const history = await invoke('get_history');
        const tbody = document.getElementById('history-table-body');
        tbody.innerHTML = '';
        history.slice(0, 50).forEach(run => {
            const tr = document.createElement('tr');
            tr.innerHTML = `
                <td style="padding: 12px; border-bottom: 1px solid var(--border); font-size: 0.85rem;">${new Date(run.timestamp).toLocaleString()}</td>
                <td style="padding: 12px; border-bottom: 1px solid var(--border); font-size: 0.85rem;">${run.site_id}</td>
                <td style="padding: 12px; border-bottom: 1px solid var(--border); font-size: 0.85rem;">${run.login}</td>
                <td style="padding: 12px; border-bottom: 1px solid var(--border); font-size: 0.85rem;"><span style="color: ${run.status === 'Success' ? 'var(--success)' : 'var(--error)'}">${run.status}</span></td>
                <td style="padding: 12px; border-bottom: 1px solid var(--border); font-size: 0.85rem; opacity: 0.6;">${run.extracted_data}</td>
            `;
            tbody.appendChild(tr);
        });
    } catch (e) {
        console.error(e);
    }
}
