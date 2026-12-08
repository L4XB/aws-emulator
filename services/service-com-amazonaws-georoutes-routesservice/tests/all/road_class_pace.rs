// SPDX-License-Identifier: CC0-1.0

//! WHICH CLASS of road a journey travels is what turns its distance into its duration.
//!
//! `RouteMatrixEntry.Distance`/`Duration` are "the total distance of travel for the route"
//! and "the expected duration of travel for the route"
//! (`smithy_query(query="shape",shape="RouteMatrixEntry")`), and the connections
//! `OptimizeWaypoints` reports are the same two numbers for one leg of a journey. The model
//! fixes no routing algorithm, so what these suites pin is the rule a ROAD answer follows:
//! travel along a road runs at that road's posted speed less what it gives up at the
//! junctions IT gives way at, and a road gives way only where the roads of its own class and
//! the classes above it meet it — at a junction with a lower class, the crossing road is the
//! one that waits. So:
//!
//! * a run along one road of a class implies that class's own pace, whichever way it heads,
//!   wherever on the globe it runs and however long it is: a through-road is not paced by
//!   the density of the streets crossing it;
//! * a journey long enough to join the through-road grid spends all but the ends of its
//!   length at the through-roads' pace, so the speed it implies is bounded BELOW by what
//!   those ends plus that pace can take ([`through_road_journey_floor_mps`]) — a journey of
//!   tens of kilometres cannot come back at a street's pace;
//! * every operation that reports a routed metric reports the same traversal, so a matrix
//!   cell, a direct route and an optimized-waypoint connection for one pair agree to the
//!   metre and the second.
//!
//! The network's parameters are the copies `all/road_graph_metrics.rs` keeps of
//! `src/state.rs`, read from there rather than kept a second time here.

use serde_json::{json, Value};

use crate::road_graph_metrics::{
    between_roads, cell, pace_mps, road_index, road_line, shortest_journey_that_joins_a_through_road_m,
    sole_connection, street_pace_mps, through_road_pace_mps, FOOTPATH_EVERY, MOTORWAY_JUNCTIONS_EVERY,
    MOTORWAY_JUNCTION_DELAY_S, MOTORWAY_SPEED_KPH, STREET_JUNCTIONS_EVERY, STREET_JUNCTION_DELAY_S,
    STREET_SPEED_KPH, TRUNK_EVERY, TRUNK_JUNCTIONS_EVERY, TRUNK_JUNCTION_DELAY_S, TRUNK_SPEED_KPH,
};
use crate::routing::{great_circle_m, int, post, routes_service, ROUTES};

/// One road class of the network, as the grid's own rule assigns it (`class_of` in
/// `src/state.rs`): the class of a road follows the grid index it sits at.
#[derive(Debug, Clone, Copy)]
enum Class {
    Motorway,
    Trunk,
    Street,
}

impl Class {
    /// The pace travel of `mode` makes along a road of this class, in metres per second.
    fn pace_mps(self, mode: &str) -> f64 {
        let (posted_kph, delay_s, junctions_every) = match self {
            Class::Motorway => (MOTORWAY_SPEED_KPH, MOTORWAY_JUNCTION_DELAY_S, MOTORWAY_JUNCTIONS_EVERY),
            Class::Trunk => (TRUNK_SPEED_KPH, TRUNK_JUNCTION_DELAY_S, TRUNK_JUNCTIONS_EVERY),
            Class::Street => (STREET_SPEED_KPH, STREET_JUNCTION_DELAY_S, STREET_JUNCTIONS_EVERY),
        };
        pace_mps(posted_kph, delay_s, junctions_every, mode)
    }

    /// The coordinate the road of this class nearest `coordinate` runs at: a motorway sits
    /// at every [`MOTORWAY_JUNCTIONS_EVERY`]th grid road, a trunk road at every
    /// [`TRUNK_EVERY`]th the motorways leave over, and a street at every index the numbered
    /// classes leave over — with every [`FOOTPATH_EVERY`]th MERIDIAN of those a footpath no
    /// vehicle may use, so a street run is driven along a parallel road or along a meridian
    /// the footpath rule leaves over.
    fn road_line(self, coordinate: f64, meridian: bool) -> f64 {
        let nearest = road_index(coordinate);
        let index = match self {
            Class::Motorway => {
                (nearest as f64 / MOTORWAY_JUNCTIONS_EVERY as f64).round() as i64 * MOTORWAY_JUNCTIONS_EVERY
            }
            Class::Trunk => {
                let mut index = (nearest as f64 / TRUNK_EVERY as f64).round() as i64 * TRUNK_EVERY;
                // A multiple of the motorway spacing is a motorway, not a trunk road.
                if index.rem_euclid(MOTORWAY_JUNCTIONS_EVERY) == 0 {
                    index += TRUNK_EVERY;
                }
                index
            }
            Class::Street => {
                let mut index = nearest;
                while index.rem_euclid(TRUNK_EVERY) == 0
                    || (meridian && index.rem_euclid(FOOTPATH_EVERY) == 0)
                {
                    index += 1;
                }
                index
            }
        };
        road_line(index)
    }
}

/// A run straight along ONE road of the network: the class of road it follows, where on the
/// globe it runs, which way it heads and how far.
///
/// Both ends are placed ON that road's grid line and midway between the roads of the other
/// orientation, so each end is matched onto the road the run follows and nothing of the
/// reported distance is travel on another road. Each is asked for as the SHORTEST route, so
/// the path is the road itself: no way through the grid between two points of one road is
/// shorter than that road.
#[tokio::test]
async fn a_run_along_one_road_is_paced_by_the_junctions_of_its_own_class() {
    let router = routes_service();
    // name, class, where the run is (latitude, longitude), whether it heads north-south,
    // how far it runs in degrees along its own axis, the travel mode.
    type Run = (&'static str, Class, f64, f64, bool, f64, &'static str);
    let runs: [Run; 8] = [
        ("a motorway east-west", Class::Motorway, 49.4, -123.1, false, 0.08, "Car"),
        ("a trunk road east-west", Class::Trunk, 49.45, -123.1, false, 0.08, "Car"),
        ("a street east-west", Class::Street, 49.4505, -123.1, false, 0.02, "Car"),
        ("a motorway north-south", Class::Motorway, 49.4, -123.1, true, 0.08, "Car"),
        ("a trunk road north-south", Class::Trunk, 49.4, -123.15, true, 0.08, "Truck"),
        ("a street north-south", Class::Street, 49.4, -123.15, true, 0.02, "Car"),
        // The southern hemisphere, near the equator, and a mode the fast classes outrun:
        // the pace is the road's and the traveller's, not the latitude's.
        ("a trunk road in the southern hemisphere", Class::Trunk, -33.87, 151.21, false, 0.08, "Car"),
        ("a trunk road by scooter", Class::Trunk, 49.45, -123.1, false, 0.08, "Scooter"),
    ];

    for (case, class, latitude, longitude, north_south, span_deg, mode) in runs {
        // The road the run follows, and the two ends on it: each end sits midway between the
        // roads that cross it, so the road the run follows is the nearest road to both.
        let (origin, destination) = if north_south {
            let along = class.road_line(longitude, true);
            (
                [along, between_roads(latitude)],
                [along, between_roads(latitude + span_deg)],
            )
        } else {
            let along = class.road_line(latitude, false);
            (
                [between_roads(longitude), along],
                [between_roads(longitude + span_deg), along],
            )
        };

        let summary = route_summary(&router, origin, destination, mode, "ShortestRoute", case).await;
        let (distance, duration) = (int(&summary, "Distance", case), int(&summary, "Duration", case));
        assert!(
            distance > 0 && duration > 0,
            "case {case:?}: a run along a road covers ground and takes time, got {summary:?}"
        );
        let implied = distance as f64 / duration as f64;
        let pace = class.pace_mps(mode);
        assert!(
            (implied - pace).abs() <= 0.5,
            "case {case:?}: this road carries travel of {mode:?} at {pace:.2} m/s — its posted \
             speed less what it gives up at the junctions of its own class — so a run along it \
             implies that pace, got {distance} m in {duration} s, i.e. {implied:.2} m/s"
        );
    }
}

/// The slowest speed, in metres per second, a journey of `distance_m` that can reach the
/// through-road grid may imply.
///
/// The grid is joined and left at the access points its own roads meet one another in,
/// `access_m` apart, so the way through it travels at most one of those spacings on the local
/// streets at each end and the rest of its length at the through-roads' own pace — and the
/// way the service answers with is the CHEAPEST one, so it is no slower than that. The
/// detour onto the grid is counted into the length travelled on the through-roads, which
/// only lowers the bound further.
fn through_road_journey_floor_mps(distance_m: f64, access_m: f64, mode: &str) -> f64 {
    let on_streets = (2.0 * access_m).min(distance_m);
    let on_through_roads = distance_m + 2.0 * access_m - on_streets;
    distance_m / (on_streets / street_pace_mps(mode) + on_through_roads / through_road_pace_mps(mode))
}

/// A journey long enough to join the through-road grid is paced by THOSE roads: all but the
/// access detour at each of its ends is travelled at their pace, so the speed it implies
/// cannot fall to a street's.
///
/// The rows span separation (from just over the access spacing to hundreds of kilometres),
/// bearing, hemisphere and travel mode — including a mode the through-roads outrun (a
/// scooter) and one barred from them altogether (a pedestrian), for which the floor is the
/// traveller's own pace. Every row is asked of all three operations that report a routed
/// metric, which must agree: one traversal serves them all.
#[tokio::test]
async fn a_journey_that_joins_the_through_roads_is_paced_by_them_and_the_operations_agree() {
    let router = routes_service();
    // name, origin, destination.
    let journeys: [(&str, [f64; 2], [f64; 2]); 6] = [
        ("ten kilometres east", [-123.1017, 49.2823], [-122.9643, 49.2823]),
        ("twenty kilometres north", [-123.1017, 49.2823], [-123.1017, 49.4631]),
        ("fifty kilometres diagonally", [-123.1017, 49.2823], [-122.6, 49.05]),
        ("two hundred kilometres north to south", [-122.3321, 47.6062], [-122.6784, 45.8]),
        ("a hundred kilometres west to east", [-122.3321, 47.6062], [-120.9, 47.6062]),
        ("a diagonal journey in the southern hemisphere", [151.2093, -33.8688], [150.6, -34.3]),
    ];

    for (journey, origin, destination) in journeys {
        let separation = great_circle_m(origin, destination);
        let access = shortest_journey_that_joins_a_through_road_m((origin[1] + destination[1]) / 2.0);
        assert!(
            separation > access,
            "case {journey:?}: the row must be long enough to join the through-roads, whose access \
             points are {access:.0} m apart, got {separation:.0} m"
        );

        for mode in ["Car", "Truck", "Scooter", "Pedestrian"] {
            let case = &format!("{journey}, {mode}");
            let summary = route_summary(&router, origin, destination, mode, "FastestRoute", case).await;
            let (distance, duration) = (int(&summary, "Distance", case), int(&summary, "Duration", case));
            assert!(
                distance > 0 && duration > 0,
                "case {case:?}: a journey covers ground and takes time, got {summary:?}"
            );

            // One traversal: the matrix cell and the optimized-waypoint connection for this
            // pair are the same path, so they report the same two numbers.
            let cell = cell(&router, origin, destination, mode, "FastestRoute", case).await;
            let connection = sole_connection(&router, origin, destination, mode, "FastestRoute", case).await;
            for (operation, reported) in [
                ("the matrix cell", (int(&cell, "Distance", case), int(&cell, "Duration", case))),
                (
                    "the optimized-waypoint connection",
                    (
                        int(&connection, "Distance", case),
                        int(&connection, "TravelDuration", case),
                    ),
                ),
            ] {
                assert_eq!(
                    reported,
                    (distance, duration),
                    "case {case:?}: {operation} is the same traversal as the direct route, so it \
                     reports the same distance and duration, got {reported:?} against \
                     {:?}",
                    (distance, duration)
                );
            }

            let implied = distance as f64 / duration as f64;
            let floor = through_road_journey_floor_mps(distance as f64, access, mode);
            assert!(
                implied + 0.1 >= floor,
                "case {case:?}: a {separation:.0} m journey joins the through-road grid, whose \
                 access points are {access:.0} m apart, so it travels all but those ends at the \
                 {:.2} m/s those roads carry it at and implies {floor:.2} m/s at least, got \
                 {distance} m in {duration} s, i.e. {implied:.2} m/s",
                through_road_pace_mps(mode)
            );
        }
    }
}

/// The summary of the direct route between two positions.
async fn route_summary(
    router: &smithy_server_runtime::MultiServiceRouter,
    origin: [f64; 2],
    destination: [f64; 2],
    travel_mode: &str,
    objective: &str,
    case: &str,
) -> Value {
    let (status, answer, _) = post(
        router,
        ROUTES,
        &json!({
            "Origin": origin,
            "Destination": destination,
            "TravelMode": travel_mode,
            "OptimizeRoutingFor": objective,
        }),
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: expected 200, got {status} with {answer:?}");
    answer["Routes"][0]["Summary"].clone()
}
