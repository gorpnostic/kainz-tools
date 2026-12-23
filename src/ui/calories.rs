//! Calories: what you ate today by meal, against a daily goal (set by hand or worked out from your body and
//! activity), with protein / carbs / fat, water, the week at a glance, and workouts from Fitness added back
//! in. Foods come from a built-in list of common ones, your own, recent picks, and an online search
//! (Open Food Facts, only when you ask).

use super::cards::{self, panel};
use super::fitness::{self, thousands};
use super::widgets::{self as w, MenuItem};
use crate::app::App;
use crate::sys::net;
use crate::theme::{font, glyph, icon, light, semi, Palette};
use chrono::{Duration, NaiveDate};
use egui::{self, pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const GLYPH: &str = "\u{ED56}";
const DROP: &str = "\u{EB42}";
const CHEVRON_LEFT: &str = "\u{E76B}";

pub fn hue() -> Color32 {
    Color32::from_rgb(0x8C, 0xC8, 0x4B)
}
pub const PROTEIN: Color32 = Color32::from_rgb(0x5B, 0x9B, 0xF5);
pub const CARBS: Color32 = Color32::from_rgb(0xF2, 0xB1, 0x3A);
pub const FAT: Color32 = Color32::from_rgb(0xE8, 0x6A, 0xC5);
const WATER: Color32 = Color32::from_rgb(0x4F, 0xB3, 0xF6);
const OVER: Color32 = Color32::from_rgb(0xF0, 0x6A, 0x6A);

pub const MEALS: [&str; 4] = ["Breakfast", "Lunch", "Dinner", "Snacks"];
/// macro splits: name, protein / carbs / fat as shares of the calories
pub const SPLITS: [(&str, f32, f32, f32); 3] = [("Balanced", 0.30, 0.40, 0.30), ("High protein", 0.40, 0.35, 0.25), ("Low carb", 0.35, 0.20, 0.45)];
pub const ACTIVITY: [(&str, &str, f32); 5] = [("Desk", "Little or no exercise", 1.2), ("Light", "Exercise 1-3 days a week", 1.375), ("Moderate", "Exercise 3-5 days a week", 1.55), ("Active", "Hard exercise 6-7 days", 1.725), ("Athlete", "Training twice a day", 1.9)];
pub const AIMS: [(&str, f32); 3] = [("Lose", -500.0), ("Maintain", 0.0), ("Gain", 300.0)];

/// Common foods: name, one serving, grams in it, kcal, protein, carbs, fat (per serving; typical values).
pub const FOODS: &[(&str, &str, f32, f32, f32, f32, f32)] = &[
    ("Egg", "1 large (50 g)", 50.0, 72.0, 6.3, 0.4, 4.8),
    ("Egg white", "1 large (33 g)", 33.0, 17.0, 3.6, 0.2, 0.1),
    ("Oatmeal, cooked", "1 cup (234 g)", 234.0, 166.0, 5.9, 28.0, 3.6),
    ("Rolled oats, dry", "1/2 cup (40 g)", 40.0, 150.0, 5.0, 27.0, 2.5),
    ("Greek yogurt, plain nonfat", "1 cup (227 g)", 227.0, 133.0, 23.0, 8.0, 0.9),
    ("Greek yogurt, plain whole milk", "1 cup (227 g)", 227.0, 220.0, 20.0, 9.0, 11.0),
    ("Corn flakes", "1 cup (28 g)", 28.0, 100.0, 2.0, 24.0, 0.1),
    ("Granola", "1/2 cup (60 g)", 60.0, 270.0, 6.0, 38.0, 11.0),
    ("Bagel, plain", "1 medium (105 g)", 105.0, 277.0, 11.0, 55.0, 1.4),
    ("Pancake", "1 pancake, 6 in (77 g)", 77.0, 175.0, 5.0, 22.0, 7.0),
    ("Waffle, frozen", "1 waffle (35 g)", 35.0, 95.0, 2.0, 15.0, 3.0),
    ("Bacon", "1 slice, cooked (8 g)", 8.0, 43.0, 3.0, 0.1, 3.3),
    ("Sausage link, pork", "1 link (25 g)", 25.0, 85.0, 4.5, 0.4, 7.3),
    ("White bread", "1 slice (28 g)", 28.0, 75.0, 2.6, 14.0, 1.0),
    ("Whole wheat bread", "1 slice (32 g)", 32.0, 81.0, 4.0, 14.0, 1.1),
    ("Butter", "1 tbsp (14 g)", 14.0, 102.0, 0.1, 0.0, 11.5),
    ("Peanut butter", "2 tbsp (32 g)", 32.0, 190.0, 7.0, 7.0, 16.0),
    ("Jam", "1 tbsp (20 g)", 20.0, 56.0, 0.1, 14.0, 0.0),
    ("Honey", "1 tbsp (21 g)", 21.0, 64.0, 0.1, 17.0, 0.0),
    ("Cream cheese", "2 tbsp (29 g)", 29.0, 99.0, 1.7, 1.6, 9.8),
    ("Milk, whole", "1 cup (244 g)", 244.0, 149.0, 7.7, 11.7, 7.9),
    ("Milk, 2%", "1 cup (244 g)", 244.0, 122.0, 8.1, 11.7, 4.8),
    ("Milk, skim", "1 cup (245 g)", 245.0, 83.0, 8.3, 12.2, 0.2),
    ("Oat milk", "1 cup (240 g)", 240.0, 120.0, 3.0, 16.0, 5.0),
    ("Almond milk, unsweetened", "1 cup (240 g)", 240.0, 30.0, 1.0, 1.0, 2.5),
    ("Orange juice", "1 cup (248 g)", 248.0, 112.0, 1.7, 26.0, 0.5),
    ("Coffee, black", "1 cup (237 g)", 237.0, 2.0, 0.3, 0.0, 0.0),
    ("Latte, whole milk", "16 fl oz (473 g)", 473.0, 220.0, 12.0, 18.0, 11.0),
    ("Banana", "1 medium (118 g)", 118.0, 105.0, 1.3, 27.0, 0.4),
    ("Apple", "1 medium (182 g)", 182.0, 95.0, 0.5, 25.0, 0.3),
    ("Orange", "1 medium (131 g)", 131.0, 62.0, 1.2, 15.4, 0.2),
    ("Strawberries", "1 cup (152 g)", 152.0, 49.0, 1.0, 11.7, 0.5),
    ("Blueberries", "1 cup (148 g)", 148.0, 84.0, 1.1, 21.4, 0.5),
    ("Grapes", "1 cup (151 g)", 151.0, 104.0, 1.1, 27.3, 0.2),
    ("Watermelon", "1 cup, diced (152 g)", 152.0, 46.0, 0.9, 11.5, 0.2),
    ("Avocado", "1/2 avocado (100 g)", 100.0, 160.0, 2.0, 8.5, 14.7),
    ("Pineapple", "1 cup, chunks (165 g)", 165.0, 82.0, 0.9, 21.6, 0.2),
    ("Mango", "1 cup, pieces (165 g)", 165.0, 99.0, 1.4, 24.7, 0.6),
    ("Peach", "1 medium (150 g)", 150.0, 59.0, 1.4, 14.3, 0.4),
    ("Pear", "1 medium (178 g)", 178.0, 101.0, 0.6, 27.0, 0.2),
    ("Raisins", "1/4 cup (40 g)", 40.0, 120.0, 1.2, 32.0, 0.2),
    ("Broccoli, cooked", "1 cup (156 g)", 156.0, 55.0, 3.7, 11.2, 0.6),
    ("Spinach, raw", "1 cup (30 g)", 30.0, 7.0, 0.9, 1.1, 0.1),
    ("Carrot", "1 medium (61 g)", 61.0, 25.0, 0.6, 5.8, 0.1),
    ("Salad greens", "2 cups (85 g)", 85.0, 15.0, 1.2, 2.9, 0.2),
    ("Tomato", "1 medium (123 g)", 123.0, 22.0, 1.1, 4.8, 0.2),
    ("Cucumber", "1 cup, sliced (104 g)", 104.0, 16.0, 0.7, 3.8, 0.1),
    ("Bell pepper", "1 medium (119 g)", 119.0, 31.0, 1.0, 7.2, 0.4),
    ("Potato, baked", "1 medium (173 g)", 173.0, 161.0, 4.3, 36.6, 0.2),
    ("Sweet potato, baked", "1 medium (114 g)", 114.0, 103.0, 2.3, 23.6, 0.2),
    ("Corn on the cob", "1 ear (103 g)", 103.0, 99.0, 3.5, 21.6, 1.5),
    ("Green beans, cooked", "1 cup (125 g)", 125.0, 44.0, 2.4, 9.9, 0.4),
    ("Peas, cooked", "1 cup (160 g)", 160.0, 134.0, 8.6, 25.0, 0.4),
    ("Onion", "1 medium (110 g)", 110.0, 44.0, 1.2, 10.3, 0.1),
    ("Mushrooms", "1 cup, sliced (70 g)", 70.0, 15.0, 2.2, 2.3, 0.2),
    ("White rice, cooked", "1 cup (158 g)", 158.0, 205.0, 4.3, 44.5, 0.4),
    ("Brown rice, cooked", "1 cup (195 g)", 195.0, 218.0, 4.5, 45.8, 1.6),
    ("Pasta, cooked", "1 cup (140 g)", 140.0, 221.0, 8.1, 43.2, 1.3),
    ("Quinoa, cooked", "1 cup (185 g)", 185.0, 222.0, 8.1, 39.4, 3.6),
    ("Couscous, cooked", "1 cup (157 g)", 157.0, 176.0, 6.0, 36.5, 0.3),
    ("Flour tortilla", "1 medium, 8 in (49 g)", 49.0, 146.0, 3.9, 24.6, 3.6),
    ("Corn tortilla", "1 tortilla (26 g)", 26.0, 57.0, 1.5, 11.6, 0.7),
    ("Burger bun", "1 bun (52 g)", 52.0, 146.0, 5.0, 26.0, 2.3),
    ("Chicken breast, cooked", "100 g", 100.0, 165.0, 31.0, 0.0, 3.6),
    ("Chicken thigh, cooked", "100 g", 100.0, 209.0, 26.0, 0.0, 10.9),
    ("Ground beef 85%, cooked", "100 g", 100.0, 250.0, 26.0, 0.0, 15.4),
    ("Steak, sirloin, cooked", "100 g", 100.0, 220.0, 29.0, 0.0, 11.0),
    ("Pork loin, cooked", "100 g", 100.0, 242.0, 27.3, 0.0, 13.9),
    ("Salmon, cooked", "100 g", 100.0, 206.0, 22.0, 0.0, 12.0),
    ("Tuna, canned in water", "1 can, drained (120 g)", 120.0, 139.0, 30.6, 0.0, 1.0),
    ("Shrimp, cooked", "100 g", 100.0, 99.0, 24.0, 0.2, 0.3),
    ("Turkey, deli slices", "2 oz (56 g)", 56.0, 60.0, 10.0, 2.0, 1.0),
    ("Tofu, firm", "100 g", 100.0, 144.0, 17.3, 2.8, 8.7),
    ("Black beans, cooked", "1 cup (172 g)", 172.0, 227.0, 15.2, 40.8, 0.9),
    ("Lentils, cooked", "1 cup (198 g)", 198.0, 230.0, 17.9, 39.9, 0.8),
    ("Chickpeas, cooked", "1 cup (164 g)", 164.0, 269.0, 14.5, 45.0, 4.2),
    ("Hummus", "2 tbsp (30 g)", 30.0, 50.0, 2.4, 4.3, 2.9),
    ("Whey protein", "1 scoop (30 g)", 30.0, 120.0, 24.0, 3.0, 1.5),
    ("Protein bar", "1 bar (60 g)", 60.0, 200.0, 20.0, 22.0, 7.0),
    ("Protein shake, ready to drink", "11 fl oz (325 g)", 325.0, 160.0, 30.0, 5.0, 3.0),
    ("Cheddar cheese", "1 slice (28 g)", 28.0, 113.0, 7.0, 0.4, 9.3),
    ("Mozzarella", "1 oz (28 g)", 28.0, 85.0, 6.3, 0.6, 6.3),
    ("Cottage cheese, 2%", "1/2 cup (113 g)", 113.0, 92.0, 11.9, 5.1, 2.5),
    ("Parmesan, grated", "1 tbsp (5 g)", 5.0, 21.0, 1.9, 0.2, 1.4),
    ("String cheese", "1 stick (28 g)", 28.0, 80.0, 7.0, 1.0, 6.0),
    ("Ice cream, vanilla", "1/2 cup (66 g)", 66.0, 137.0, 2.3, 15.6, 7.3),
    ("Almonds", "1 oz, 23 nuts (28 g)", 28.0, 164.0, 6.0, 6.1, 14.2),
    ("Peanuts", "1 oz (28 g)", 28.0, 166.0, 6.7, 6.1, 14.1),
    ("Cashews", "1 oz (28 g)", 28.0, 157.0, 5.2, 8.6, 12.4),
    ("Walnuts", "1 oz (28 g)", 28.0, 185.0, 4.3, 3.9, 18.5),
    ("Trail mix", "1/4 cup (38 g)", 38.0, 175.0, 5.0, 17.0, 11.0),
    ("Potato chips", "1 oz (28 g)", 28.0, 152.0, 2.0, 15.0, 10.0),
    ("Popcorn, air-popped", "3 cups (24 g)", 24.0, 93.0, 3.0, 18.6, 1.1),
    ("Pretzels", "1 oz (28 g)", 28.0, 108.0, 2.9, 22.7, 0.8),
    ("Rice cake", "1 cake (9 g)", 9.0, 35.0, 0.7, 7.3, 0.3),
    ("Beef jerky", "1 oz (28 g)", 28.0, 116.0, 9.4, 3.1, 7.3),
    ("Granola bar", "1 bar (35 g)", 35.0, 140.0, 2.5, 22.0, 5.0),
    ("Dark chocolate, 70-85%", "1 oz (28 g)", 28.0, 170.0, 2.2, 13.0, 12.1),
    ("Milk chocolate bar", "1 bar (44 g)", 44.0, 235.0, 3.4, 26.0, 13.0),
    ("Chocolate chip cookie", "1 cookie (30 g)", 30.0, 140.0, 1.5, 19.0, 7.0),
    ("Cheeseburger", "1 single, fast food (119 g)", 119.0, 300.0, 15.0, 33.0, 12.0),
    ("Burger with cheese, quarter pound", "1 burger (200 g)", 200.0, 520.0, 30.0, 42.0, 26.0),
    ("Pizza, cheese", "1 slice, large (107 g)", 107.0, 285.0, 12.2, 35.7, 10.4),
    ("Pizza, pepperoni", "1 slice, large (111 g)", 111.0, 313.0, 13.0, 35.0, 13.2),
    ("French fries", "1 medium (117 g)", 117.0, 365.0, 3.9, 48.0, 17.0),
    ("Chicken nuggets", "6 pieces (96 g)", 96.0, 250.0, 14.0, 15.0, 15.0),
    ("Beef taco, crunchy", "1 taco (78 g)", 78.0, 170.0, 8.0, 13.0, 10.0),
    ("Chicken burrito", "1 large (400 g)", 400.0, 760.0, 45.0, 85.0, 26.0),
    ("California roll", "6 pieces (180 g)", 180.0, 255.0, 9.0, 38.0, 7.0),
    ("Instant ramen", "1 package (85 g)", 85.0, 380.0, 9.0, 52.0, 14.0),
    ("Mac and cheese", "1 cup (200 g)", 200.0, 350.0, 10.0, 47.0, 13.0),
    ("Spaghetti with meat sauce", "1 cup (250 g)", 250.0, 330.0, 16.0, 40.0, 11.0),
    ("Caesar salad with chicken", "1 bowl (300 g)", 300.0, 440.0, 32.0, 16.0, 28.0),
    ("Turkey sandwich", "1 sandwich (200 g)", 200.0, 360.0, 22.0, 40.0, 12.0),
    ("Peanut butter and jelly sandwich", "1 sandwich (100 g)", 100.0, 395.0, 12.0, 50.0, 18.0),
    ("Grilled cheese sandwich", "1 sandwich (120 g)", 120.0, 470.0, 19.0, 29.0, 31.0),
    ("Fried rice", "1 cup (198 g)", 198.0, 330.0, 12.0, 41.0, 12.0),
    ("Hot dog with bun", "1 hot dog (98 g)", 98.0, 270.0, 10.5, 24.0, 15.0),
    ("Chicken noodle soup", "1 cup (240 g)", 240.0, 75.0, 4.0, 9.0, 2.4),
    ("Cola", "12 fl oz can (368 g)", 368.0, 140.0, 0.0, 39.0, 0.0),
    ("Diet cola", "12 fl oz can (355 g)", 355.0, 0.0, 0.0, 0.0, 0.0),
    ("Energy drink", "16 fl oz can (480 g)", 480.0, 210.0, 0.0, 54.0, 0.0),
    ("Sports drink", "20 fl oz (591 g)", 591.0, 140.0, 0.0, 36.0, 0.0),
    ("Fruit smoothie", "16 fl oz (480 g)", 480.0, 250.0, 3.0, 60.0, 1.0),
    ("Beer", "12 fl oz (356 g)", 356.0, 153.0, 1.6, 12.6, 0.0),
    ("Light beer", "12 fl oz (354 g)", 354.0, 103.0, 0.9, 5.8, 0.0),
    ("Red wine", "5 fl oz (148 g)", 148.0, 125.0, 0.1, 3.8, 0.0),
    ("Olive oil", "1 tbsp (13.5 g)", 13.5, 119.0, 0.0, 0.0, 13.5),
    ("Mayonnaise", "1 tbsp (14 g)", 14.0, 94.0, 0.1, 0.1, 10.3),
    ("Ketchup", "1 tbsp (17 g)", 17.0, 20.0, 0.2, 5.0, 0.0),
    ("Ranch dressing", "2 tbsp (30 g)", 30.0, 130.0, 0.4, 1.8, 13.4),
    ("Sugar", "1 tsp (4 g)", 4.0, 16.0, 0.0, 4.2, 0.0),
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Food {
    pub name: String,
    pub brand: String,
    /// one serving: "1 cup (158 g)", "100 g"
    pub serving: String,
    /// grams in a serving, 0 = unknown (then it's logged in servings only)
    pub grams: f32,
    /// per serving
    pub kcal: f32,
    pub protein: f32,
    pub carbs: f32,
    pub fat: f32,
}

impl Food {
    fn builtin(t: &(&str, &str, f32, f32, f32, f32, f32)) -> Food {
        Food { name: t.0.into(), brand: String::new(), serving: t.1.into(), grams: t.2, kcal: t.3, protein: t.4, carbs: t.5, fat: t.6 }
    }
    fn same(&self, o: &Food) -> bool {
        self.name == o.name && self.brand == o.brand && self.serving == o.serving
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub id: u64,
    /// index into MEALS
    pub meal: usize,
    pub food: Food,
    /// servings
    pub qty: f32,
}

impl Entry {
    pub fn kcal(&self) -> f32 {
        self.food.kcal * self.qty
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    pub items: Vec<Entry>,
    /// glasses
    pub water: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Body {
    pub male: bool,
    pub age: f32,
    pub cm: f32,
    /// index into ACTIVITY
    pub activity: usize,
    /// index into AIMS
    pub aim: usize,
}

impl Default for Body {
    fn default() -> Self {
        Body { male: true, age: 30.0, cm: 175.0, activity: 1, aim: 1 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// kcal a day
    pub goal: f32,
    /// index into SPLITS
    pub split: usize,
    /// glasses a day
    pub water_goal: u32,
    /// workouts logged in Fitness add to what's left
    pub count_exercise: bool,
    /// the goal came from the body calculator (shown in the goal dialog)
    pub worked_out: bool,
    pub body: Body,
    /// by day, yyyy-mm-dd
    pub log: BTreeMap<String, Day>,
    pub mine: Vec<Food>,
    /// most recent first
    pub recent: Vec<Food>,
    pub next_id: u64,
}

impl Default for Saved {
    fn default() -> Self {
        Saved { goal: 2000.0, split: 0, water_goal: 8, count_exercise: true, worked_out: false, body: Body::default(), log: BTreeMap::new(), mine: Vec::new(), recent: Vec::new(), next_id: 1 }
    }
}

#[derive(Default)]
pub struct State {
    /// the day shown; None = today
    day: Option<NaiveDate>,
    add: Option<Add>,
    goal: Option<GoalForm>,
}

struct Add {
    meal: usize,
    query: String,
    online: Option<Vec<Food>>,
    online_for: String,
    searching: Option<net::Slot<Vec<Food>>>,
    err: Option<String>,
    pick: Option<Food>,
    /// servings, or grams when `grams` is on
    amount: f32,
    in_grams: bool,
    quick: bool,
    quick_food: Food,
    save_mine: bool,
    focus: bool,
    /// changing an entry already logged
    editing: Option<u64>,
}

impl Add {
    fn new(meal: usize) -> Add {
        Add { meal, query: String::new(), online: None, online_for: String::new(), searching: None, err: None, pick: None, amount: 1.0, in_grams: false, quick: false, quick_food: Food::default(), save_mine: false, focus: true, editing: None }
    }
}

struct GoalForm {
    calc: bool,
    goal: f32,
    split: usize,
    water: f32,
    count_exercise: bool,
    body: Body,
    /// in the units shown
    weight: f32,
    feet: f32,
    inches: f32,
}

// ---------------------------------------------------------------- numbers

/// The meal that fits the time of day (index into MEALS).
pub fn meal_now() -> usize {
    match chrono::Timelike::hour(&chrono::Local::now()) {
        4..=10 => 0,
        11..=15 => 1,
        16..=21 => 2,
        _ => 3,
    }
}

/// Opens "Add food" on today, for `meal` or the one that fits the time of day.
pub fn open_add(app: &mut App, meal: Option<usize>) {
    let m = meal.unwrap_or_else(meal_now);
    app.calories.day = None;
    app.calories.add = Some(Add::new(m));
}

pub fn today() -> NaiveDate {
    super::calendar::today()
}

fn shown_day(app: &App) -> NaiveDate {
    app.calories.day.unwrap_or_else(today)
}

pub fn day(app: &App, d: NaiveDate) -> Option<&Day> {
    app.s.calories.log.get(&fitness::day_key(d))
}

pub fn eaten(app: &App, d: NaiveDate) -> f32 {
    day(app, d).map_or(0.0, |x| x.items.iter().map(|e| e.kcal()).sum())
}

pub fn macros(app: &App, d: NaiveDate) -> [f32; 3] {
    let mut m = [0.0; 3];
    if let Some(x) = day(app, d) {
        for e in &x.items {
            m[0] += e.food.protein * e.qty;
            m[1] += e.food.carbs * e.qty;
            m[2] += e.food.fat * e.qty;
        }
    }
    m
}

/// Grams of protein, carbs, fat for a goal and split.
pub fn macro_goals(goal: f32, split: usize) -> [f32; 3] {
    let s = SPLITS[split.min(SPLITS.len() - 1)];
    [goal * s.1 / 4.0, goal * s.2 / 4.0, goal * s.3 / 9.0]
}

/// Mifflin-St Jeor resting burn (kcal/day).
pub fn bmr(b: &Body, kg: f32) -> f32 {
    10.0 * kg + 6.25 * b.cm - 5.0 * b.age + if b.male { 5.0 } else { -161.0 }
}

/// What the body calculator gives: resting, maintenance, goal.
pub fn worked_out(b: &Body, kg: f32) -> (f32, f32, f32) {
    let r = bmr(b, kg);
    let m = r * ACTIVITY[b.activity.min(4)].2;
    let g = (m + AIMS[b.aim.min(2)].1).max(1200.0);
    (r, m, (g / 10.0).round() * 10.0)
}

fn exercise(app: &App, d: NaiveDate) -> f32 {
    if app.s.calories.count_exercise { fitness::burned_on(app, d).round() } else { 0.0 }
}

pub fn left(app: &App, d: NaiveDate) -> f32 {
    app.s.calories.goal + exercise(app, d) - eaten(app, d)
}

pub fn tile_line(app: &App) -> String {
    let t = today();
    if day(app, t).is_none_or(|d| d.items.is_empty()) {
        return "Nothing logged today".into();
    }
    let l = left(app, t);
    if l >= 0.0 { format!("{} kcal left today", thousands(l)) } else { format!("{} kcal over today", thousands(-l)) }
}

fn day_label(d: NaiveDate) -> String {
    match (today() - d).num_days() {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        -1 => "Tomorrow".into(),
        _ => d.format("%A, %B %-d").to_string(),
    }
}

fn amount_text(e: &Entry) -> String {
    let q = w::fmt_num(e.qty, 2);
    if (e.qty - 1.0).abs() < 1e-3 { e.food.serving.clone() } else { format!("{} \u{00D7} {}", if q.is_empty() { "0".into() } else { q }, e.food.serving) }
}

// ---------------------------------------------------------------- changes

fn next_id(app: &mut App) -> u64 {
    let id = app.s.calories.next_id.max(1);
    app.s.calories.next_id = id + 1;
    id
}

fn remember(app: &mut App, f: &Food) {
    let r = &mut app.s.calories.recent;
    r.retain(|x| !x.same(f));
    r.insert(0, f.clone());
    r.truncate(30);
}

pub fn log_food(app: &mut App, d: NaiveDate, meal: usize, food: Food, qty: f32) {
    let id = next_id(app);
    remember(app, &food);
    app.s.calories.log.entry(fitness::day_key(d)).or_default().items.push(Entry { id, meal, food, qty });
}

fn remove_entry(app: &mut App, d: NaiveDate, id: u64) {
    if let Some(x) = app.s.calories.log.get_mut(&fitness::day_key(d)) {
        x.items.retain(|e| e.id != id);
    }
}

// ---------------------------------------------------------------- page

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let d = shown_day(app);
    let sub = if d == today() { d.format("%A, %B %-d").to_string() } else { day_label(d) };
    let title_sub = if d == today() { sub } else { format!("{sub} (not today)") };
    let body = crate::app::page_title(ui, &p, content, "Calories", &title_sub);
    // day switcher + goal, top right
    let gb = Rect::from_min_size(pos2(body.right() - 96.0, content.top() + 14.0), vec2(96.0, 32.0));
    if cards::icon_text_button(ui, &p, gb, Id::new("cal-goal"), glyph::SETTINGS, "Goal", false) {
        open_goal(app);
    }
    let nx = Rect::from_min_size(pos2(gb.left() - 16.0 - 34.0, gb.top()), vec2(34.0, 32.0));
    let tb = Rect::from_min_size(pos2(nx.left() - 4.0 - 74.0, gb.top()), vec2(74.0, 32.0));
    let pv = Rect::from_min_size(pos2(tb.left() - 4.0 - 34.0, gb.top()), vec2(34.0, 32.0));
    if cards::tool_button(ui, &p, pv, Id::new("cal-prev"), CHEVRON_LEFT, "Day before") {
        app.calories.day = Some(d - Duration::days(1));
    }
    if cards::button_at(ui, &p, tb, Id::new("cal-today"), "Today", false, d != today()) {
        app.calories.day = None;
    }
    if cards::tool_button(ui, &p, nx, Id::new("cal-next"), glyph::CHEVRON_RIGHT, "Day after") && d < today() {
        app.calories.day = if d + Duration::days(1) >= today() { None } else { Some(d + Duration::days(1)) };
    }

    let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(body));
    sui.set_clip_rect(body.expand2(vec2(6.0, 0.0)));
    egui::ScrollArea::vertical().id_salt("calories").auto_shrink([false, false]).show(&mut sui, |ui| {
        page_body(app, ui, &p, body.width(), d);
    });

    if let Some(pick) = app.take_pick("cal:") {
        let parts: Vec<&str> = pick.split(':').collect();
        let id = parts.get(2).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        match parts.get(1).copied() {
            Some("del") => remove_entry(app, d, id),
            Some("edit") => {
                if let Some(e) = day(app, d).and_then(|x| x.items.iter().find(|e| e.id == id)).cloned() {
                    let mut a = Add::new(e.meal);
                    a.amount = e.qty;
                    a.pick = Some(e.food);
                    a.editing = Some(id);
                    a.focus = false;
                    app.calories.add = Some(a);
                }
            }
            Some("again") => {
                if let Some(e) = day(app, d).and_then(|x| x.items.iter().find(|e| e.id == id)).cloned() {
                    log_food(app, today(), e.meal, e.food, e.qty);
                    app.toast(format!("Added to today's {}", MEALS[e.meal].to_lowercase()));
                }
            }
            Some("mine") => {
                if let Some(e) = day(app, d).and_then(|x| x.items.iter().find(|e| e.id == id)).cloned() {
                    if !app.s.calories.mine.iter().any(|m| m.same(&e.food)) {
                        app.s.calories.mine.push(e.food);
                    }
                    app.toast("Saved to My foods");
                }
            }
            _ => {}
        }
    }
    add_dialog(app, ui, &p);
    goal_dialog(app, ui, &p);
}

fn page_body(app: &mut App, ui: &mut Ui, p: &Palette, wd: f32, d: NaiveDate) {
    let gap = 12.0;
    let top_h = 250.0;
    let meal_rows: Vec<usize> = (0..4).map(|m| day(app, d).map_or(0, |x| x.items.iter().filter(|e| e.meal == m).count())).collect();
    let meal_h = |m: usize| 56.0 + (meal_rows[m] as f32 * 44.0).max(44.0) + 12.0;
    let row1 = meal_h(0).max(meal_h(1));
    let row2 = meal_h(2).max(meal_h(3));
    let total = top_h + gap + row1 + gap + row2 + 16.0;
    let (area, _) = ui.allocate_exact_size(vec2(wd, total), Sense::hover());
    let left_w = ((wd - gap) * 0.6).floor();
    let sr = Rect::from_min_size(area.min, vec2(left_w, top_h));
    summary(app, ui, p, sr, d);
    let wr = Rect::from_min_size(pos2(sr.right() + gap, area.top()), vec2(wd - gap - left_w, top_h));
    week(app, ui, p, wr, d);
    let half = (wd - gap) / 2.0;
    for m in 0..4 {
        let y = area.top() + top_h + gap + if m < 2 { 0.0 } else { row1 + gap };
        let x = area.left() + if m % 2 == 0 { 0.0 } else { half + gap };
        let r = Rect::from_min_size(pos2(x, y), vec2(half, if m < 2 { row1 } else { row2 }));
        meal_card(app, ui, p, r, d, m);
    }
}

fn summary(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, d: NaiveDate) {
    panel(ui, p, r);
    let goal = app.s.calories.goal;
    let food = eaten(app, d);
    let ex = exercise(app, d);
    let left = goal + ex - food;
    // ring
    let c = pos2(r.left() + 108.0, r.top() + 112.0);
    let budget = (goal + ex).max(1.0);
    let frac = (food / budget).clamp(0.0, 1.0);
    let over = left < 0.0;
    cards::ring(ui.painter(), c, 78.0, 13.0, frac, if p.dark { p.g(0x38) } else { p.g(0xE4) }, if over { OVER } else { hue() });
    ui.painter().text(c - vec2(0.0, 8.0), Align2::CENTER_CENTER, thousands(left.abs()), light(34.0), p.text);
    ui.painter().text(c + vec2(0.0, 22.0), Align2::CENTER_CENTER, if over { "kcal over" } else { "kcal left" }, font(13.0), if over { OVER } else { p.text2 });
    // goal - food + exercise
    let x = r.left() + 222.0;
    let col_w = ((r.right() - 20.0 - x) / 3.0).max(60.0);
    for (i, (label, v, col)) in [("Goal", thousands(goal), p.text), ("Food", thousands(food), p.text), ("Exercise", format!("+{}", thousands(ex)), if ex > 0.0 { fitness::hue() } else { p.text3 })].into_iter().enumerate() {
        let cx = x + i as f32 * col_w;
        ui.painter().text(pos2(cx, r.top() + 30.0), Align2::LEFT_CENTER, label, font(12.0), p.text2);
        ui.painter().text(pos2(cx, r.top() + 54.0), Align2::LEFT_CENTER, v, semi(18.0), col);
    }
    // macros
    let goals = macro_goals(goal, app.s.calories.split);
    let have = macros(app, d);
    for (i, (name, col)) in [("Protein", PROTEIN), ("Carbs", CARBS), ("Fat", FAT)].into_iter().enumerate() {
        let y = r.top() + 92.0 + i as f32 * 34.0;
        let bw = r.right() - 20.0 - x;
        ui.painter().text(pos2(x, y), Align2::LEFT_CENTER, name, semi(12.0), p.text);
        ui.painter().text(pos2(x + bw, y), Align2::RIGHT_CENTER, format!("{} / {} g", have[i].round(), goals[i].round()), font(12.0), p.text2);
        let br = Rect::from_min_size(pos2(x, y + 10.0), vec2(bw, 6.0));
        ui.painter().rect_filled(br, w::r(3), if p.dark { p.g(0x38) } else { p.g(0xE4) });
        let f = (have[i] / goals[i].max(1.0)).clamp(0.0, 1.0);
        if f > 0.0 {
            ui.painter().rect_filled(Rect::from_min_size(br.min, vec2((bw * f).max(6.0), 6.0)), w::r(3), col);
        }
    }
    // water
    let wy = r.bottom() - 30.0;
    let goal_w = app.s.calories.water_goal.max(1);
    let have_w = day(app, d).map_or(0, |x| x.water);
    ui.painter().text(pos2(r.left() + 20.0, wy), Align2::LEFT_CENTER, "Water", semi(13.0), p.text);
    let mut set_w = None;
    for i in 0..goal_w.max(have_w).min(16) {
        let cc = pos2(r.left() + 84.0 + i as f32 * 26.0, wy);
        let hr = Rect::from_center_size(cc, vec2(24.0, 28.0));
        let resp = ui.interact(hr, Id::new("cal-water").with(i), Sense::click());
        let on = i < have_w;
        ui.painter().text(cc, Align2::CENTER_CENTER, DROP, icon(17.0), if on { WATER } else if resp.hovered() { p.text2 } else { p.text3.gamma_multiply(0.6) });
        if resp.clicked() {
            set_w = Some(if on && i + 1 == have_w { i } else { i + 1 });
        }
    }
    let more = Rect::from_center_size(pos2(r.left() + 84.0 + goal_w.max(have_w).min(16) as f32 * 26.0 + 4.0, wy), vec2(26.0, 26.0));
    if cards::tool_button(ui, p, more, Id::new("cal-water-more"), glyph::ADD, "One more glass") {
        set_w = Some(have_w + 1);
    }
    ui.painter().text(pos2(r.right() - 20.0, wy), Align2::RIGHT_CENTER, format!("{} of {} glasses", have_w, goal_w), font(12.0), p.text3);
    if let Some(n) = set_w {
        app.s.calories.log.entry(fitness::day_key(d)).or_default().water = n;
    }
}

fn week(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, d: NaiveDate) {
    panel(ui, p, r);
    ui.painter().text(pos2(r.left() + 18.0, r.top() + 24.0), Align2::LEFT_CENTER, "Last 7 days", semi(14.0), p.text);
    let days: Vec<NaiveDate> = (0..7).rev().map(|k| d - Duration::days(k)).collect();
    let vals: Vec<f32> = days.iter().map(|x| eaten(app, *x)).collect();
    let logged: Vec<f32> = vals.iter().copied().filter(|v| *v > 0.0).collect();
    if !logged.is_empty() {
        let avg = logged.iter().sum::<f32>() / logged.len() as f32;
        ui.painter().text(pos2(r.right() - 18.0, r.top() + 24.0), Align2::RIGHT_CENTER, format!("Avg {} kcal", thousands(avg)), font(12.0), p.text3);
    }
    let goal = app.s.calories.goal;
    let plot = Rect::from_min_max(pos2(r.left() + 18.0, r.top() + 52.0), pos2(r.right() - 18.0, r.bottom() - 34.0));
    let max = vals.iter().copied().fold(goal * 1.15, f32::max);
    let gy = plot.bottom() - goal / max * plot.height();
    let mut x = plot.left();
    while x < plot.right() {
        ui.painter().line_segment([pos2(x, gy), pos2((x + 6.0).min(plot.right()), gy)], Stroke::new(1.0, p.text3));
        x += 10.0;
    }
    ui.painter().text(pos2(plot.right(), gy - 9.0), Align2::RIGHT_CENTER, format!("Goal {}", thousands(goal)), font(11.0), p.text3);
    let slot = plot.width() / 7.0;
    let mut go = None;
    for (i, (day_d, v)) in days.iter().zip(&vals).enumerate() {
        let cx = plot.left() + slot * (i as f32 + 0.5);
        let bw = (slot * 0.52).min(30.0);
        let h = (v / max * plot.height()).max(if *v > 0.0 { 4.0 } else { 0.0 });
        let br = Rect::from_min_max(pos2(cx - bw / 2.0, plot.bottom() - h), pos2(cx + bw / 2.0, plot.bottom()));
        let sel = *day_d == d;
        let over = *v > goal + exercise(app, *day_d);
        let col = if over { OVER } else { hue() };
        if *v > 0.0 {
            ui.painter().rect_filled(br, w::r(4), if sel { col } else { col.gamma_multiply(0.55) });
        } else {
            ui.painter().rect_filled(Rect::from_min_max(pos2(br.left(), plot.bottom() - 2.0), br.max), w::r(1), p.text3.gamma_multiply(0.4));
        }
        ui.painter().text(pos2(cx, r.bottom() - 20.0), Align2::CENTER_CENTER, day_d.format("%a").to_string(), if sel { semi(11.0) } else { font(11.0) }, if sel { p.text } else { p.text3 });
        let hit = Rect::from_min_max(pos2(cx - slot / 2.0, plot.top()), pos2(cx + slot / 2.0, r.bottom() - 10.0));
        let resp = ui.interact(hit, Id::new("cal-wk").with(i), Sense::click());
        if resp.hovered() {
            resp.clone().on_hover_text(format!("{}: {} kcal", day_d.format("%a, %b %-d"), thousands(*v)));
        }
        if resp.clicked() {
            go = Some(*day_d);
        }
    }
    if let Some(g) = go {
        app.calories.day = if g >= today() { None } else { Some(g) };
    }
}

fn meal_card(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, d: NaiveDate, m: usize) {
    panel(ui, p, r);
    let items: Vec<Entry> = day(app, d).map(|x| x.items.iter().filter(|e| e.meal == m).cloned().collect()).unwrap_or_default();
    let total: f32 = items.iter().map(|e| e.kcal()).sum();
    ui.painter().text(pos2(r.left() + 18.0, r.top() + 28.0), Align2::LEFT_CENTER, MEALS[m], semi(15.0), p.text);
    let ab = Rect::from_min_size(pos2(r.right() - 12.0 - 34.0, r.top() + 11.0), vec2(34.0, 34.0));
    if total > 0.0 {
        ui.painter().text(pos2(ab.left() - 8.0, r.top() + 28.0), Align2::RIGHT_CENTER, format!("{} kcal", thousands(total)), font(13.0), p.text2);
    }
    let mut open_add = cards::tool_button(ui, p, ab, Id::new("cal-add").with(m), glyph::ADD, &format!("Add to {}", MEALS[m].to_lowercase()));
    let mut menu = None;
    let mut del = None;
    for (i, e) in items.iter().enumerate() {
        let row = Rect::from_min_size(pos2(r.left() + 8.0, r.top() + 52.0 + i as f32 * 44.0), vec2(r.width() - 16.0, 42.0));
        let resp = ui.interact(row, Id::new("cal-e").with(e.id), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(row, w::r(5), p.hover);
        }
        let right_pad = if resp.hovered() { 120.0 } else { 90.0 };
        let clip = ui.painter().with_clip_rect(Rect::from_min_max(row.min, pos2(row.right() - right_pad, row.bottom())));
        let name = if e.food.brand.is_empty() { e.food.name.clone() } else { format!("{} \u{00B7} {}", e.food.name, e.food.brand) };
        clip.text(pos2(row.left() + 10.0, row.top() + 14.0), Align2::LEFT_CENTER, name, font(13.0), p.text);
        clip.text(pos2(row.left() + 10.0, row.top() + 30.0), Align2::LEFT_CENTER, amount_text(e), font(11.0), p.text3);
        let kx = if resp.hovered() { row.right() - 40.0 } else { row.right() - 10.0 };
        ui.painter().text(pos2(kx, row.center().y), Align2::RIGHT_CENTER, thousands(e.kcal()), semi(13.0), p.text);
        if resp.hovered() {
            let db = Rect::from_center_size(pos2(row.right() - 18.0, row.center().y), vec2(28.0, 28.0));
            if cards::tool_button(ui, p, db, Id::new("cal-del").with(e.id), glyph::DELETE, "Remove") {
                del = Some(e.id);
                continue;
            }
        }
        if resp.clicked() {
            menu = Some((e.id, None));
        } else if resp.secondary_clicked() {
            menu = Some((e.id, resp.interact_pointer_pos()));
        }
    }
    if items.is_empty() {
        let row = Rect::from_min_size(pos2(r.left() + 8.0, r.top() + 52.0), vec2(r.width() - 16.0, 40.0));
        let resp = ui.interact(row, Id::new("cal-empty").with(m), Sense::click());
        ui.painter().rect_stroke(row, w::r(6), Stroke::new(1.0, if resp.hovered() { hue() } else { p.control_border }), StrokeKind::Inside);
        ui.painter().text(row.center(), Align2::CENTER_CENTER, format!("Add {}", MEALS[m].to_lowercase()), font(13.0), if resp.hovered() { p.text } else { p.text3 });
        open_add |= resp.clicked();
    }
    if open_add {
        app.calories.add = Some(Add::new(m));
    }
    if let Some(id) = del {
        remove_entry(app, d, id);
    }
    match menu {
        Some((id, None)) => {
            if let Some(e) = items.iter().find(|e| e.id == id) {
                let mut a = Add::new(e.meal);
                a.amount = e.qty;
                a.pick = Some(e.food.clone());
                a.editing = Some(id);
                a.focus = false;
                app.calories.add = Some(a);
            }
        }
        Some((id, Some(pos))) => {
            let mut items = vec![MenuItem::act(w::sid(format!("cal:edit:{id}")), "Change amount", glyph::EDIT)];
            if d != today() {
                items.push(MenuItem::act(w::sid(format!("cal:again:{id}")), "Add to today too", glyph::COPY));
            }
            items.push(MenuItem::act(w::sid(format!("cal:mine:{id}")), "Save to My foods", glyph::STAR));
            items.push(MenuItem::Sep);
            items.push(MenuItem::act(w::sid(format!("cal:del:{id}")), "Remove", glyph::DELETE));
            app.open_menu(ui.ctx(), pos, items);
        }
        None => {}
    }
}

// ---------------------------------------------------------------- adding food

/// Open Food Facts full-text search (Search-a-licious). Per serving when the product says how big one is,
/// else per 100 g.
pub fn search_online(q: String) -> Result<Vec<Food>, String> {
    let url = format!("https://search.openfoodfacts.org/search?q={}&page_size=24&langs=en&fields=product_name,brands,nutriments,serving_size,serving_quantity", net::enc(&q));
    let v: serde_json::Value = serde_json::from_str(&net::get(&url)?).map_err(|_| "Unexpected answer from Open Food Facts".to_string())?;
    let hits = v["hits"].as_array().cloned().unwrap_or_default();
    Ok(hits.iter().filter_map(parse_hit).take(20).collect())
}

fn parse_hit(h: &serde_json::Value) -> Option<Food> {
    let name = match &h["product_name"] {
        serde_json::Value::String(s) => s.trim().to_string(),
        serde_json::Value::Object(m) => m.get("en").or_else(|| m.values().next()).and_then(|v| v.as_str()).unwrap_or("").trim().to_string(),
        _ => String::new(),
    };
    if name.is_empty() {
        return None;
    }
    let n = &h["nutriments"];
    let num = |k: &str| n[k].as_f64().map(|x| x as f32);
    let kcal100 = num("energy-kcal_100g").or_else(|| num("energy_100g").map(|kj| kj / 4.184))?;
    if !kcal100.is_finite() || kcal100 < 0.0 || kcal100 > 950.0 {
        return None;
    }
    let brand = match &h["brands"] {
        serde_json::Value::Array(a) => a.first().and_then(|b| b.as_str()).unwrap_or("").to_string(),
        serde_json::Value::String(s) => s.split(',').next().unwrap_or("").to_string(),
        _ => String::new(),
    };
    let brand = brand.split_once(':').map(|(_, b)| b.to_string()).unwrap_or(brand).trim().to_string();
    let sq = h["serving_quantity"].as_f64().map(|x| x as f32).or_else(|| h["serving_quantity"].as_str().and_then(|s| s.parse().ok())).filter(|g| *g > 0.0 && *g < 2000.0);
    let (serving, grams) = match (sq, h["serving_size"].as_str()) {
        (Some(g), Some(s)) if !s.trim().is_empty() => (s.trim().to_string(), g),
        (Some(g), _) => (format!("{} g", w::fmt_num(g, 0)), g),
        _ => ("100 g".to_string(), 100.0),
    };
    let k = grams / 100.0;
    Some(Food {
        name,
        brand,
        serving,
        grams,
        kcal: (kcal100 * k).round(),
        protein: num("proteins_100g").unwrap_or(0.0) * k,
        carbs: num("carbohydrates_100g").unwrap_or(0.0) * k,
        fat: num("fat_100g").unwrap_or(0.0) * k,
    })
}

/// Local matches for the add dialog: your foods, then recent, then the built-in list.
pub fn local_matches(app: &App, q: &str) -> Vec<(Food, &'static str)> {
    let q = q.trim().to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let hit = |f: &Food| words.iter().all(|wd| f.name.to_lowercase().contains(wd) || f.brand.to_lowercase().contains(wd));
    let mut out: Vec<(Food, &'static str)> = Vec::new();
    let push = |f: Food, tag: &'static str, out: &mut Vec<(Food, &'static str)>| {
        if !out.iter().any(|(x, _)| x.same(&f)) {
            out.push((f, tag));
        }
    };
    if q.is_empty() {
        for f in app.s.calories.recent.iter().take(12) {
            push(f.clone(), "Recent", &mut out);
        }
        for f in &app.s.calories.mine {
            push(f.clone(), "My foods", &mut out);
        }
        if out.is_empty() {
            for t in FOODS.iter().take(40) {
                push(Food::builtin(t), "Common foods", &mut out);
            }
        }
        return out;
    }
    for f in app.s.calories.mine.iter().filter(|f| hit(f)) {
        push(f.clone(), "My foods", &mut out);
    }
    for f in app.s.calories.recent.iter().filter(|f| hit(f)) {
        push(f.clone(), "Recent", &mut out);
    }
    let mut built: Vec<Food> = FOODS.iter().map(Food::builtin).filter(|f| hit(f)).collect();
    // names that start with the query first
    built.sort_by_key(|f| !f.name.to_lowercase().starts_with(&q));
    for f in built {
        push(f, "Common foods", &mut out);
    }
    out
}

fn add_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    let Some(mut a) = app.calories.add.take() else { return };
    let d = shown_day(app);
    if let Some(r) = net::take(&mut a.searching) {
        match r {
            Ok(v) => {
                a.err = if v.is_empty() { Some("Nothing found online".into()) } else { None };
                a.online = Some(v);
            }
            Err(e) => a.err = Some(e),
        }
    }
    let matches = if a.pick.is_none() && !a.quick { local_matches(app, &a.query) } else { Vec::new() };
    let mut out = None;
    let mut go_online = false;
    let mut chosen: Option<Food> = None;
    let title = if a.editing.is_some() { "Change amount".to_string() } else { format!("Add to {}", MEALS[a.meal].to_lowercase()) };
    let ready = (a.pick.is_some() && a.amount > 0.0) || (a.quick && a.quick_food.kcal > 0.0);
    w::dialog(ui.ctx(), p, &title, 580.0, |ui| {
        let x0 = ui.max_rect().left() + 24.0;
        let fw = 532.0;
        let row = |ui: &mut Ui, h: f32| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
            Rect::from_min_size(pos2(x0, r.top()), vec2(fw, h))
        };
        let r = row(ui, 32.0);
        if let Some(i) = cards::segmented(ui, p, r, Id::new("cal-meal"), &MEALS, a.meal) {
            a.meal = i;
        }
        ui.add_space(14.0);
        if let Some(food) = a.pick.clone() {
            // ---- amount for the picked food
            let r = row(ui, 64.0);
            ui.painter().rect_filled(r, w::r(6), if p.dark { p.g(0x33) } else { p.g(0xF3) });
            let clip = ui.painter().with_clip_rect(r.shrink(4.0));
            clip.text(pos2(r.left() + 16.0, r.top() + 22.0), Align2::LEFT_CENTER, &food.name, semi(15.0), p.text);
            let sub = if food.brand.is_empty() { format!("{} kcal per {}", thousands(food.kcal), food.serving) } else { format!("{} \u{00B7} {} kcal per {}", food.brand, thousands(food.kcal), food.serving) };
            clip.text(pos2(r.left() + 16.0, r.top() + 44.0), Align2::LEFT_CENTER, sub, font(12.0), p.text2);
            ui.add_space(16.0);
            let r = row(ui, 36.0);
            ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Amount", font(13.0), p.text2);
            let br = Rect::from_min_size(pos2(r.left() + 84.0, r.top() + 2.0), vec2(100.0, 32.0));
            w::num_box(ui, p, br, Id::new("cal-amount"), &mut a.amount, if a.in_grams { 0 } else { 2 }, "1");
            if food.grams > 0.0 {
                let sr = Rect::from_min_size(pos2(br.right() + 12.0, r.top() + 2.0), vec2(200.0, 32.0));
                if let Some(i) = cards::segmented(ui, p, sr, Id::new("cal-unit"), &["Servings", "Grams"], a.in_grams as usize) {
                    let g = i == 1;
                    if g != a.in_grams {
                        a.amount = if g { (a.amount * food.grams).round() } else { ((a.amount / food.grams) * 100.0).round() / 100.0 };
                        a.in_grams = g;
                    }
                }
            } else {
                ui.painter().text(pos2(br.right() + 12.0, r.center().y), Align2::LEFT_CENTER, "servings", font(13.0), p.text2);
            }
            ui.add_space(18.0);
            let qty = if a.in_grams && food.grams > 0.0 { a.amount / food.grams } else { a.amount };
            let r = row(ui, 56.0);
            let kr = ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, thousands(food.kcal * qty), light(40.0), p.text);
            ui.painter().text(pos2(kr.right() + 8.0, r.center().y + 8.0), Align2::LEFT_CENTER, "kcal", font(14.0), p.text2);
            let mut mx = kr.right() + 80.0;
            for (name, v, col) in [("Protein", food.protein, PROTEIN), ("Carbs", food.carbs, CARBS), ("Fat", food.fat, FAT)] {
                ui.painter().circle_filled(pos2(mx, r.center().y - 9.0), 4.0, col);
                ui.painter().text(pos2(mx + 10.0, r.center().y - 9.0), Align2::LEFT_CENTER, name, font(12.0), p.text2);
                ui.painter().text(pos2(mx, r.center().y + 12.0), Align2::LEFT_CENTER, format!("{:.1} g", v * qty), semi(15.0), p.text);
                mx += 92.0;
            }
            ui.add_space(14.0);
            out = if a.editing.is_some() { w::dialog_buttons(ui, p, &[("Save", true), ("Cancel", false)], ready).map(|i| [0, 2][i]) } else { w::dialog_buttons(ui, p, &[("Add", true), ("Back", false), ("Cancel", false)], ready) };
        } else if a.quick {
            // ---- quick add
            let r = row(ui, 32.0);
            ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Name", font(13.0), p.text2);
            let resp = w::text_box_at(ui, p, Rect::from_min_max(pos2(r.left() + 84.0, r.top()), r.max), Id::new("cal-q-name"), &mut a.quick_food.name, "Leftover pizza, Mom's lasagna\u{2026}");
            if a.focus {
                resp.request_focus();
                a.focus = false;
            }
            ui.add_space(12.0);
            let r = row(ui, 32.0);
            ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Calories", font(13.0), p.text2);
            w::num_box(ui, p, Rect::from_min_size(pos2(r.left() + 84.0, r.top()), vec2(100.0, 32.0)), Id::new("cal-q-kcal"), &mut a.quick_food.kcal, 0, "0");
            ui.painter().text(pos2(r.left() + 194.0, r.center().y), Align2::LEFT_CENTER, "kcal", font(13.0), p.text2);
            ui.add_space(12.0);
            let r = row(ui, 32.0);
            ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Macros", font(13.0), p.text2);
            let mut mx = r.left() + 84.0;
            for (label, v, id) in [("protein", &mut a.quick_food.protein, "cal-q-p"), ("carbs", &mut a.quick_food.carbs, "cal-q-c"), ("fat", &mut a.quick_food.fat, "cal-q-f")] {
                w::num_box(ui, p, Rect::from_min_size(pos2(mx, r.top()), vec2(64.0, 32.0)), Id::new(id), v, 1, "0");
                ui.painter().text(pos2(mx + 70.0, r.center().y), Align2::LEFT_CENTER, format!("g {label}"), font(12.0), p.text2);
                mx += 150.0;
            }
            ui.add_space(12.0);
            let r = row(ui, 28.0);
            let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(r.left() + 80.0, r.top()), vec2(300.0, 28.0))));
            w::checkbox(&mut cu, p, &mut a.save_mine, "Save to My foods");
            ui.add_space(14.0);
            out = w::dialog_buttons(ui, p, &[("Add", true), ("Back", false), ("Cancel", false)], ready);
        } else {
            // ---- search
            let r = row(ui, 34.0);
            let sr = Rect::from_min_size(r.min, vec2(fw - 130.0, 34.0));
            let resp = w::text_box_at(ui, p, sr, Id::new("cal-q"), &mut a.query, "Search foods");
            if a.focus {
                resp.request_focus();
                a.focus = false;
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !a.query.trim().is_empty() {
                go_online = true;
            }
            let ob = Rect::from_min_size(pos2(sr.right() + 8.0, r.top() + 1.0), vec2(122.0, 32.0));
            if cards::icon_text_button(ui, p, ob, Id::new("cal-online"), glyph::WEB, "Online", false) && !a.query.trim().is_empty() {
                go_online = true;
            }
            ui.add_space(10.0);
            let (lr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 340.0), Sense::hover());
            let list_r = Rect::from_min_size(pos2(x0 - 4.0, lr.top()), vec2(fw + 8.0, 340.0));
            let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(list_r));
            lui.set_clip_rect(list_r);
            egui::ScrollArea::vertical().id_salt("cal-list").auto_shrink([false, false]).show(&mut lui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let row_ui = |ui: &mut Ui, f: &Food, tag: &str, last_tag: &mut String| {
                    if tag != last_tag.as_str() {
                        let (cr, _) = ui.allocate_exact_size(vec2(fw, 28.0), Sense::hover());
                        ui.painter().text(pos2(cr.left() + 10.0, cr.center().y + 3.0), Align2::LEFT_CENTER, tag, semi(12.0), p.text2);
                        *last_tag = tag.to_string();
                    }
                    let (rr, resp) = ui.allocate_exact_size(vec2(fw, 44.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(rr, w::r(5), p.hover);
                    }
                    let clip = ui.painter().with_clip_rect(Rect::from_min_max(rr.min, pos2(rr.right() - 90.0, rr.bottom())));
                    clip.text(pos2(rr.left() + 10.0, rr.top() + 15.0), Align2::LEFT_CENTER, &f.name, font(14.0), p.text);
                    let sub = if f.brand.is_empty() { f.serving.clone() } else { format!("{} \u{00B7} {}", f.brand, f.serving) };
                    clip.text(pos2(rr.left() + 10.0, rr.top() + 32.0), Align2::LEFT_CENTER, sub, font(12.0), p.text3);
                    ui.painter().text(pos2(rr.right() - 42.0, rr.center().y), Align2::RIGHT_CENTER, thousands(f.kcal), semi(14.0), p.text);
                    ui.painter().text(pos2(rr.right() - 10.0, rr.center().y + 1.0), Align2::RIGHT_CENTER, "kcal", font(11.0), p.text3);
                    resp.clicked()
                };
                let mut lt = String::new();
                for (f, tag) in &matches {
                    if row_ui(ui, f, tag, &mut lt) {
                        chosen = Some(f.clone());
                    }
                }
                if a.searching.is_some() {
                    let (cr, _) = ui.allocate_exact_size(vec2(fw, 40.0), Sense::hover());
                    ui.painter().text(pos2(cr.left() + 10.0, cr.center().y), Align2::LEFT_CENTER, "Searching Open Food Facts\u{2026}", font(13.0), p.text2);
                } else if let Some(list) = &a.online {
                    for f in list {
                        if row_ui(ui, f, "Online (Open Food Facts)", &mut lt) {
                            chosen = Some(f.clone());
                        }
                    }
                }
                if let Some(e) = &a.err {
                    let (cr, _) = ui.allocate_exact_size(vec2(fw, 36.0), Sense::hover());
                    ui.painter().text(pos2(cr.left() + 10.0, cr.center().y), Align2::LEFT_CENTER, e, font(13.0), p.text3);
                }
                if matches.is_empty() && a.online.is_none() && a.searching.is_none() && a.err.is_none() {
                    let (cr, _) = ui.allocate_exact_size(vec2(fw, 60.0), Sense::hover());
                    ui.painter().text(pos2(cr.left() + 10.0, cr.top() + 20.0), Align2::LEFT_CENTER, "No match in your foods or the common list", font(13.0), p.text2);
                    ui.painter().text(pos2(cr.left() + 10.0, cr.top() + 42.0), Align2::LEFT_CENTER, "Press Enter to search Open Food Facts (millions of packaged foods)", font(12.0), p.text3);
                }
            });
            ui.add_space(6.0);
            let r = row(ui, 32.0);
            let qb = Rect::from_min_size(r.min, vec2(170.0, 32.0));
            if cards::icon_text_button(ui, p, qb, Id::new("cal-quick"), glyph::EDIT, "Quick add", false) {
                a.quick = true;
                a.focus = true;
                a.quick_food = Food { name: a.query.trim().to_string(), serving: "1 serving".into(), ..Default::default() };
            }
            ui.add_space(10.0);
            out = w::dialog_buttons(ui, p, &[("Cancel", false)], true).map(|_| 2);
        }
    });
    if let Some(f) = chosen {
        a.pick = Some(f);
        a.amount = 1.0;
        a.in_grams = false;
    }
    if go_online {
        let q = a.query.trim().to_string();
        if q != a.online_for || a.online.is_none() {
            a.online_for = q.clone();
            a.online = None;
            a.err = None;
            a.searching = Some(net::spawn(move || search_online(q)));
        }
    }
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter)) && ready && (a.pick.is_some() || a.quick);
    match out {
        Some(0) => commit(app, a, d),
        None if enter => commit(app, a, d),
        Some(1) => {
            a.pick = None;
            a.quick = false;
            a.focus = true;
            if a.editing.is_some() {
                return;
            }
            app.calories.add = Some(a);
        }
        Some(_) => {}
        None if esc => {}
        None => app.calories.add = Some(a),
    }
}

fn commit(app: &mut App, a: Add, d: NaiveDate) {
    if a.quick {
        let mut f = a.quick_food;
        if f.name.trim().is_empty() {
            f.name = "Quick add".into();
        }
        f.name = f.name.trim().to_string();
        if f.serving.is_empty() {
            f.serving = "1 serving".into();
        }
        if a.save_mine && !app.s.calories.mine.iter().any(|m| m.same(&f)) {
            app.s.calories.mine.push(f.clone());
        }
        log_food(app, d, a.meal, f, 1.0);
        return;
    }
    let Some(food) = a.pick else { return };
    let qty = if a.in_grams && food.grams > 0.0 { a.amount / food.grams } else { a.amount };
    match a.editing {
        Some(id) => {
            if let Some(e) = app.s.calories.log.get_mut(&fitness::day_key(d)).and_then(|x| x.items.iter_mut().find(|e| e.id == id)) {
                e.qty = qty;
                e.meal = a.meal;
            }
        }
        None => log_food(app, d, a.meal, food, qty),
    }
}

// ---------------------------------------------------------------- goal

fn open_goal(app: &mut App) {
    let c = &app.s.calories;
    let lb = fitness::lbs(app);
    let kg = fitness::body_kg(app).unwrap_or(if c.body.male { 80.0 } else { 65.0 });
    let inch = c.body.cm / 2.54;
    app.calories.goal = Some(GoalForm {
        calc: c.worked_out,
        goal: c.goal,
        split: c.split,
        water: c.water_goal as f32,
        count_exercise: c.count_exercise,
        body: c.body.clone(),
        weight: (fitness::to_disp(kg, lb) * 10.0).round() / 10.0,
        feet: (inch / 12.0).floor(),
        inches: (inch % 12.0).round(),
    });
}

fn goal_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    let Some(mut f) = app.calories.goal.take() else { return };
    let lb = fitness::lbs(app);
    let mut out = None;
    w::dialog(ui.ctx(), p, "Daily goal", 560.0, |ui| {
        let x0 = ui.max_rect().left() + 24.0;
        let fw = 512.0;
        let lx = 110.0;
        let row = |ui: &mut Ui, h: f32| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
            Rect::from_min_size(pos2(x0, r.top()), vec2(fw, h))
        };
        let label = |ui: &Ui, r: Rect, t: &str| {
            ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, t, font(13.0), p.text2);
        };
        let r = row(ui, 32.0);
        if let Some(i) = cards::segmented(ui, p, r, Id::new("cal-g-mode"), &["Work it out for me", "Set it myself"], (!f.calc) as usize) {
            f.calc = i == 0;
        }
        ui.add_space(16.0);
        if f.calc {
            let r = row(ui, 32.0);
            label(ui, r, "Body");
            if let Some(i) = cards::segmented(ui, p, Rect::from_min_size(pos2(r.left() + lx, r.top()), vec2(170.0, 32.0)), Id::new("cal-g-sex"), &["Male", "Female"], (!f.body.male) as usize) {
                f.body.male = i == 0;
            }
            let ar = Rect::from_min_size(pos2(r.left() + lx + 190.0, r.top()), vec2(64.0, 32.0));
            w::num_box(ui, p, ar, Id::new("cal-g-age"), &mut f.body.age, 0, "30");
            ui.painter().text(pos2(ar.right() + 8.0, r.center().y), Align2::LEFT_CENTER, "years old", font(13.0), p.text2);
            ui.add_space(10.0);
            let r = row(ui, 32.0);
            label(ui, r, "Height");
            if lb {
                let a1 = Rect::from_min_size(pos2(r.left() + lx, r.top()), vec2(56.0, 32.0));
                w::num_box(ui, p, a1, Id::new("cal-g-ft"), &mut f.feet, 0, "5");
                ui.painter().text(pos2(a1.right() + 6.0, r.center().y), Align2::LEFT_CENTER, "ft", font(13.0), p.text2);
                let a2 = Rect::from_min_size(pos2(a1.right() + 30.0, r.top()), vec2(56.0, 32.0));
                w::num_box(ui, p, a2, Id::new("cal-g-in"), &mut f.inches, 0, "10");
                ui.painter().text(pos2(a2.right() + 6.0, r.center().y), Align2::LEFT_CENTER, "in", font(13.0), p.text2);
                f.body.cm = (f.feet * 12.0 + f.inches) * 2.54;
            } else {
                let a1 = Rect::from_min_size(pos2(r.left() + lx, r.top()), vec2(80.0, 32.0));
                w::num_box(ui, p, a1, Id::new("cal-g-cm"), &mut f.body.cm, 0, "175");
                ui.painter().text(pos2(a1.right() + 8.0, r.center().y), Align2::LEFT_CENTER, "cm", font(13.0), p.text2);
            }
            let wr = Rect::from_min_size(pos2(r.left() + lx + 190.0, r.top()), vec2(80.0, 32.0));
            w::num_box(ui, p, wr, Id::new("cal-g-w"), &mut f.weight, 1, "0");
            ui.painter().text(pos2(wr.right() + 8.0, r.center().y), Align2::LEFT_CENTER, fitness::unit(lb), font(13.0), p.text2);
            ui.add_space(10.0);
            let r = row(ui, 32.0);
            label(ui, r, "Activity");
            let names: Vec<&str> = ACTIVITY.iter().map(|a| a.0).collect();
            if let Some(i) = cards::segmented(ui, p, Rect::from_min_max(pos2(r.left() + lx, r.top()), r.max), Id::new("cal-g-act"), &names, f.body.activity) {
                f.body.activity = i;
            }
            let r = row(ui, 22.0);
            ui.painter().text(pos2(r.left() + lx, r.center().y + 2.0), Align2::LEFT_CENTER, ACTIVITY[f.body.activity.min(4)].1, font(12.0), p.text3);
            ui.add_space(8.0);
            let r = row(ui, 32.0);
            label(ui, r, "Aim");
            if let Some(i) = cards::segmented(ui, p, Rect::from_min_size(pos2(r.left() + lx, r.top()), vec2(280.0, 32.0)), Id::new("cal-g-aim"), &["Lose", "Maintain", "Gain"], f.body.aim) {
                f.body.aim = i;
            }
            ui.add_space(14.0);
            let kg = fitness::from_disp(f.weight, lb);
            let (b, m, g) = worked_out(&f.body, kg);
            f.goal = g;
            let r = row(ui, 56.0);
            ui.painter().rect_filled(r, w::r(6), hue().gamma_multiply(if p.dark { 0.12 } else { 0.10 }));
            let gr = ui.painter().text(pos2(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, thousands(g), light(32.0), p.text);
            ui.painter().text(pos2(gr.right() + 8.0, r.center().y + 6.0), Align2::LEFT_CENTER, "kcal a day", font(13.0), p.text2);
            let note = format!("Resting burn {} \u{00B7} to stay the same {}", thousands(b), thousands(m));
            ui.painter().text(pos2(r.right() - 16.0, r.center().y), Align2::RIGHT_CENTER, note, font(12.0), p.text2);
        } else {
            let r = row(ui, 32.0);
            label(ui, r, "Calories");
            let br = Rect::from_min_size(pos2(r.left() + lx, r.top()), vec2(100.0, 32.0));
            w::num_box(ui, p, br, Id::new("cal-g-kcal"), &mut f.goal, 0, "2000");
            ui.painter().text(pos2(br.right() + 8.0, r.center().y), Align2::LEFT_CENTER, "kcal a day", font(13.0), p.text2);
        }
        ui.add_space(16.0);
        let r = row(ui, 32.0);
        label(ui, r, "Macros");
        let names: Vec<&str> = SPLITS.iter().map(|s| s.0).collect();
        if let Some(i) = cards::segmented(ui, p, Rect::from_min_size(pos2(r.left() + lx, r.top()), vec2(330.0, 32.0)), Id::new("cal-g-split"), &names, f.split) {
            f.split = i;
        }
        let r = row(ui, 24.0);
        let mg = macro_goals(f.goal, f.split);
        ui.painter().text(pos2(r.left() + lx, r.center().y + 2.0), Align2::LEFT_CENTER, format!("{} g protein \u{00B7} {} g carbs \u{00B7} {} g fat", mg[0].round(), mg[1].round(), mg[2].round()), font(12.0), p.text3);
        ui.add_space(10.0);
        let r = row(ui, 32.0);
        label(ui, r, "Water");
        w::stepper(ui, p, Rect::from_min_size(pos2(r.left() + lx, r.top()), vec2(130.0, 32.0)), Id::new("cal-g-water"), &mut f.water, 1.0, 1.0, 16.0, " glasses");
        ui.add_space(10.0);
        let r = row(ui, 32.0);
        label(ui, r, "Workouts");
        let tr = Rect::from_min_size(pos2(r.left() + lx, r.top()), vec2(44.0, 32.0));
        w::toggle(ui, p, tr, Id::new("cal-g-ex"), &mut f.count_exercise);
        ui.painter().text(pos2(tr.right() + 12.0, r.center().y), Align2::LEFT_CENTER, "Calories burned in Fitness add to what's left", font(13.0), p.text2);
        ui.add_space(16.0);
        out = w::dialog_buttons(ui, p, &[("Save", true), ("Cancel", false)], f.goal >= 800.0);
    });
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    match out {
        Some(0) => {
            let c = &mut app.s.calories;
            c.goal = f.goal.round();
            c.split = f.split;
            c.water_goal = f.water as u32;
            c.count_exercise = f.count_exercise;
            c.worked_out = f.calc;
            c.body = f.body.clone();
            if f.calc && f.weight > 0.0 {
                let kg = fitness::from_disp(f.weight, lb);
                if fitness::body_kg(app).is_none_or(|old| (old - kg).abs() > 0.05) {
                    let day = fitness::day_key(today());
                    let ws = &mut app.s.fitness.weights;
                    match ws.iter_mut().find(|x| x.day == day) {
                        Some(x) => x.kg = kg,
                        None => ws.push(fitness::Weigh { day, kg }),
                    }
                    ws.sort_by(|a, b| a.day.cmp(&b.day));
                }
            }
        }
        Some(_) => {}
        None if esc => {}
        None => app.calories.goal = Some(f),
    }
}

// ---------------------------------------------------------------- demo

pub fn seed_demo(app: &mut App) {
    let t = today();
    let c = &mut app.s.calories;
    c.goal = 2250.0;
    c.split = 1;
    c.worked_out = true;
    c.body = Body { male: true, age: 29.0, cm: 180.0, activity: 2, aim: 0 };
    c.log.clear();
    let f = |name: &str| FOODS.iter().find(|x| x.0 == name).map(Food::builtin).unwrap_or_default();
    let mut id = 1;
    let mut add = |c: &mut Saved, d: NaiveDate, meal: usize, food: Food, qty: f32| {
        c.log.entry(fitness::day_key(d)).or_default().items.push(Entry { id, meal, food, qty });
        id += 1;
    };
    // the last week, roughly
    let menu: [&[(&str, usize, f32)]; 4] = [
        &[("Oatmeal, cooked", 0, 1.0), ("Banana", 0, 1.0), ("Chicken burrito", 1, 1.0), ("Salmon, cooked", 2, 1.5), ("Brown rice, cooked", 2, 1.0), ("Broccoli, cooked", 2, 1.0), ("Greek yogurt, plain nonfat", 3, 1.0)],
        &[("Bagel, plain", 0, 1.0), ("Cream cheese", 0, 1.0), ("Turkey sandwich", 1, 1.0), ("Apple", 1, 1.0), ("Pizza, pepperoni", 2, 3.0), ("Beer", 2, 2.0), ("Almonds", 3, 1.0)],
        &[("Egg", 0, 3.0), ("Whole wheat bread", 0, 2.0), ("Caesar salad with chicken", 1, 1.0), ("Steak, sirloin, cooked", 2, 2.0), ("Potato, baked", 2, 1.0), ("Whey protein", 3, 1.0)],
        &[("Greek yogurt, plain nonfat", 0, 1.0), ("Blueberries", 0, 1.0), ("Granola", 0, 0.5), ("Fried rice", 1, 1.5), ("Chicken breast, cooked", 2, 2.0), ("Pasta, cooked", 2, 1.5), ("Dark chocolate, 70-85%", 3, 1.0)],
    ];
    for k in 1..=6i64 {
        let d = t - Duration::days(k);
        for (name, meal, q) in menu[(k as usize) % 4] {
            add(c, d, *meal, f(name), *q);
        }
        c.log.entry(fitness::day_key(d)).or_default().water = 5 + (k % 4) as u32;
    }
    // today: breakfast + lunch + a snack
    add(c, t, 0, f("Egg"), 2.0);
    add(c, t, 0, f("Whole wheat bread"), 2.0);
    add(c, t, 0, f("Avocado"), 1.0);
    add(c, t, 0, f("Latte, whole milk"), 1.0);
    add(c, t, 1, Food { name: "Chicken burrito bowl".into(), brand: "Homemade".into(), serving: "1 bowl".into(), grams: 0.0, kcal: 640.0, protein: 48.0, carbs: 62.0, fat: 20.0 }, 1.0);
    add(c, t, 3, f("Greek yogurt, plain nonfat"), 1.0);
    add(c, t, 3, f("Blueberries"), 0.5);
    c.log.entry(fitness::day_key(t)).or_default().water = 5;
    c.next_id = id;
    c.recent = ["Egg", "Whole wheat bread", "Avocado", "Greek yogurt, plain nonfat", "Blueberries", "Chicken breast, cooked", "Banana", "Oatmeal, cooked"].iter().map(|n| f(n)).collect();
    c.mine = vec![Food { name: "Chicken burrito bowl".into(), brand: "Homemade".into(), serving: "1 bowl".into(), grams: 0.0, kcal: 640.0, protein: 48.0, carbs: 62.0, fat: 20.0 }];
}

pub fn demo(app: &mut App, tab: usize) {
    match tab {
        1 => {
            let mut a = Add::new(2);
            a.focus = false;
            a.query = "chicken".into();
            app.calories.add = Some(a);
        }
        2 => {
            let mut a = Add::new(2);
            a.focus = false;
            a.pick = FOODS.iter().find(|x| x.0 == "Salmon, cooked").map(Food::builtin);
            a.amount = 1.5;
            app.calories.add = Some(a);
        }
        3 => open_goal(app),
        4 => app.calories.day = Some(today() - Duration::days(2)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goal_math() {
        // Mifflin-St Jeor: 80 kg, 180 cm, 30, male -> 10*80 + 6.25*180 - 5*30 + 5 = 1780
        let b = Body { male: true, age: 30.0, cm: 180.0, activity: 2, aim: 0 };
        assert!((bmr(&b, 80.0) - 1780.0).abs() < 0.01);
        let (r, m, g) = worked_out(&b, 80.0);
        assert!((r - 1780.0).abs() < 0.01 && (m - 2759.0).abs() < 0.01);
        assert_eq!(g, 2260.0);
        let f = Body { male: false, ..b.clone() };
        assert!((bmr(&f, 80.0) - 1614.0).abs() < 0.01);
        // never below 1200
        let tiny = Body { male: false, age: 80.0, cm: 140.0, activity: 0, aim: 0 };
        assert_eq!(worked_out(&tiny, 40.0).2, 1200.0);
        let mg = macro_goals(2000.0, 0);
        assert_eq!([mg[0].round(), mg[1].round(), mg[2].round()], [150.0, 200.0, 67.0]);
    }

    #[test]
    fn foods_add_up() {
        // every built-in food's calories roughly match its macros (4/4/9), allowing for fibre, alcohol, rounding
        for t in FOODS {
            let est = t.4 * 4.0 + t.5 * 4.0 + t.6 * 9.0;
            let alcohol = t.0.contains("eer") || t.0.contains("wine");
            if t.3 < 30.0 || alcohol {
                continue;
            }
            let ratio = est / t.3;
            assert!((0.78..=1.22).contains(&ratio), "{}: {} kcal listed, macros say {:.0}", t.0, t.3, est);
        }
    }

    #[test]
    fn online_hit() {
        let h: serde_json::Value = serde_json::from_str(r#"{"product_name":"Greek Yogurt","brands":["xx:Chobani"],"serving_size":"1 serving (160 g)","serving_quantity":160.0,"nutriments":{"energy-kcal_100g":86.0,"proteins_100g":8.6,"carbohydrates_100g":3.9,"fat_100g":4.0}}"#).unwrap();
        let f = parse_hit(&h).unwrap();
        assert_eq!((f.name.as_str(), f.brand.as_str(), f.serving.as_str(), f.grams, f.kcal), ("Greek Yogurt", "Chobani", "1 serving (160 g)", 160.0, 138.0));
        assert!((f.protein - 13.76).abs() < 0.01);
        // no serving size: per 100 g; energy only in kJ
        let h: serde_json::Value = serde_json::from_str(r#"{"product_name":{"en":"Oats"},"brands":"Quaker, PepsiCo","nutriments":{"energy_100g":1556}}"#).unwrap();
        let f = parse_hit(&h).unwrap();
        assert_eq!((f.name.as_str(), f.brand.as_str(), f.serving.as_str(), f.kcal), ("Oats", "Quaker", "100 g", 372.0));
        // no name or no energy: skipped
        assert!(parse_hit(&serde_json::json!({"product_name":"","nutriments":{"energy-kcal_100g":1}})).is_none());
        assert!(parse_hit(&serde_json::json!({"product_name":"X","nutriments":{}})).is_none());
    }
}
