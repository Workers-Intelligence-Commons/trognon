//! What only the kernels for graphics cards promise. These tests need a graphics card, or a
//! processor that imitates one when the variable `TROGNON_TEST_ON_PROCESSOR` is set.

mod common;
use common::*;
use trognon_vulkan::glsl;

fn given<'a>(values: &'a [f32], rest: &'a Rest) -> [(&'a str, &'a [f32]); 6] {
    [
        ("values", values),
        ("queries", &rest.queries),
        ("keys", &rest.keys),
        ("keep", &rest.keep),
        ("strength", &rest.strength),
        ("state", &rest.state),
    ]
}

/// Joined to a matrix product, linear attention does the same calculation, so no bit changes. The
/// compiler can round a product in another way once it is joined, so the product is given whole
/// numbers, which it does not round.
#[test]
fn joining_a_product_to_attention_changes_no_bit() {
    let device = card();
    // Without calculations on 16 bits, what passes inside a group keeps more digits.
    if !device.features().contains(&glsl::HALVES) {
        return;
    }
    let mut random = Random(4);
    let layer = Layer {
        tokens: 64,
        terms: 256,
        heads: 3,
        key: 64,
        corrections: 1,
    };
    let input = random.whole((layer.tokens * layer.terms) as usize, 1);
    let weights = random.whole((layer.results() * layer.terms) as usize, 1);
    let rest = rest(&layer, &mut random);
    let given = [
        &given(&[], &rest)[1..],
        &[("input", &input[..]), ("weights", &weights[..])],
    ]
    .concat();
    let program = layer.both();
    let (mut joined, mut apart) = (0, vec![]);
    // Those apart first, since the others are compared with them.
    let mut ways = ways_with(&program, device.features());
    ways.sort_by_key(|way| std::cmp::Reverse(way.len()));
    for way in ways {
        if way
            .iter()
            .any(|c| glsl::group_memory(c, device.features()) > device.group_memory())
        {
            continue;
        }
        let results = ready(&device, &program, &way).run(&device, &given);
        assert!(results[0].iter().all(|x| x.is_finite()));
        let product = |c: &trognon_gen::schedule::Schedule| {
            c.kernels
                .iter()
                .find(|b| b.source.starts_with("matrix_product"))
                .cloned()
        };
        let kernel = way.iter().find_map(product).unwrap();
        if way.len() == 2 {
            apart.push((kernel, results));
        } else {
            let same = apart
                .iter()
                .find(|a| a.0 == kernel)
                .expect("the same product, apart");
            assert!(same.1 == results, "{kernel:?}");
            joined += 1;
        }
    }
    assert!(joined > 5, "{joined}");
}

/// The clock of a card can give wrong times, so it is compared with the one of the processor.
#[test]
fn the_card_and_the_processor_agree_on_time() {
    let device = card();
    let mut random = Random(5);
    let layer = Layer {
        tokens: 256,
        terms: 16,
        heads: 24,
        key: 128,
        corrections: 3,
    };
    let values = random.halves((layer.tokens * layer.results()) as usize, 1.0);
    let rest = rest(&layer, &mut random);
    let program = layer.attention();
    let kernel = ready(
        &device,
        &program,
        &ways_with(&program, device.features())[0],
    );
    // Ten launches in a row, so that sending them takes little of the time.
    let plan = kernel.plan(&device, &given(&values, &rest), 10);
    // Other software can only make the processor wait longer, so the closest run counts.
    let mut closest = 0.0f64;
    for _ in 0..10 {
        let start = std::time::Instant::now();
        let card = plan.run().unwrap();
        let processor = start.elapsed();
        assert!(card <= processor, "{card:?} against {processor:?}");
        closest = closest.max(card.as_secs_f64() / processor.as_secs_f64());
    }
    assert!(closest > 0.5, "the card counts {closest} of the time");
}
