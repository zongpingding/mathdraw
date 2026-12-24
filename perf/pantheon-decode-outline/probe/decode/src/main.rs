use pdf_writer::{Chunk, Finish, Name, Ref};

fn main() {
    let mut chunk = Chunk::new();
    let mut dict = chunk.indirect(Ref::new(1)).dict();
    let mut arr = dict.insert(Name(b"Decode")).array();
    for x in [499.9999847_f64, 500.0000153, 500.123456789, 0.123456789] {
        arr.item(x as f32);
        println!("{} => {:.14}", x, x as f32);
    }
    arr.finish();
    dict.finish();
    println!("{}", String::from_utf8_lossy(chunk.as_bytes()));
}
