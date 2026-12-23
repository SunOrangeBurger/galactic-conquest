use sim::rules::Rules;

#[test]
fn a_faster_tick_leaves_the_engine_as_much_time() {
    let mut clock = Rules::from_toml(include_str!("../../../config/rules.toml")).unwrap().clock;
    assert_eq!((clock.tick_ms, clock.orders_ms), (5000, 4700));
    assert_eq!(clock.set_tick_ms(1000), Ok(()));
    assert_eq!((clock.tick_ms, clock.orders_ms), (1000, 700));
    assert!(clock.set_tick_ms(300).is_err(), "no time left for orders");
}
