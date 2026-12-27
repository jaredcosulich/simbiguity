import { stringFromWasm, $ } from './utils.js';

export function bindLevelSelect(onSelect) {
    $('level-select').addEventListener('click', (e) => {
        if (e.target.tagName === 'LI') {
            document.querySelectorAll('#level-select li').forEach(li => li.classList.remove('active'));
            e.target.classList.add('active');
            onSelect(e.target.dataset.level);
        }
    });
}

export function updateLevelSelectUI(w, currentLevel, solved) {
    const levelCount = w.circuits_view_puzzle_level_count();
    const ul = $("level-select");
    ul.innerHTML = "";
    for (let i = 1; i <= levelCount; i++) {
        const li = document.createElement("li");
        li.dataset.level = i.toString();
        if (i.toString() === currentLevel) li.classList.add("active");
        if (solved.includes(i.toString())) li.classList.add("solved");
        
        if (w.circuits_view_puzzle_level_title(i - 1) === 0) {
           li.textContent = `${i}. ${stringFromWasm(w)}`;
        }
        ul.appendChild(li);
    }
    
    const h2 = document.querySelector(".panel h2");
    if (h2.textContent.startsWith("Levels")) {
        h2.textContent = `Levels (${solved.length} of ${levelCount} solved)`;
    }
}

export function getLevelHintSpec(currentLevel) {
    if (String(currentLevel) === "9") {
        return {
            text: "The fixed cell is flat — select Battery and click the flat cell on the board (or use Swap in fresh cell). Watch a cell drain over time in the ",
            linkHref: "../rc-charging/#torch",
            linkText: "RC charging demo (#torch)",
            suffix: ".",
        };
    }
    return {
        text: "Click a part to select it, then click two snap points on the board to place it.",
        linkHref: null,
        linkText: null,
        suffix: "",
    };
}

export function updateLevelHintUI(currentLevel) {
    const hint = $("hint");
    if (!hint) return;
    const spec = getLevelHintSpec(currentLevel);
    hint.textContent = "";
    if (spec.linkHref) {
        hint.append(document.createTextNode(spec.text));
        const link = document.createElement("a");
        link.href = spec.linkHref;
        link.textContent = spec.linkText;
        hint.append(link, document.createTextNode(spec.suffix));
    } else {
        hint.textContent = spec.text;
    }
}
