@cam @reach @avoidance
Feature: Reach analysis, vertical-wall chaining, resolved stock conversions, and boundary previews
  As a CNC machinist
  I want reach checks, vertical-wall extraction, resolved stock conversions, boundary previews, and avoid-region routing to honor geometric and safety contracts
  So that deep features, overhangs, rotary shafts, and fixtures machine without interference

  Scenario Outline: Machinability reach analysis flags depth, corner, and reach hazards for <case>
    Given a reach analysis setup configured for <case>
    When I run machinability reach analysis on the setup
    Then the reach analysis report matches the <case> hazard counts and depth bounds

    Examples:
      | case                         |
      | short-stickout-deep-pocket   |
      | tight-corner-oversized-mill  |
      | long-reach-tapered-ball      |
      | twist-drill-hole-fit         |
      | rotary-shaft-reach           |

  Scenario Outline: Vertical wall selection, boundary clipping, and specialized 3D/rotary strategies for <case>
    Given an advanced CAM geometry workflow configured for <case>
    When I generate the advanced CAM geometry workflow for <case>
    Then the advanced CAM geometry workflow for <case> produces verified cutting geometry

    Examples:
      | case                            |
      | vertical-wall-pocket-chain      |
      | contour-exact-boundary-clip     |
      | rotary-sim-helical-flowline     |
      | deburr-explicit-edge-chains     |
      | multi-hole-thread-mill-2opt     |
      | overhang-guarded-waterline      |
      | island-rest-stock-pocket        |

  Scenario Outline: Resolved stock mode conversions and ray intersections obey geometric bounds for <case>
    Given a resolved stock conversion or raycast case for <case>
    When I execute the resolved stock conversion or raycast for <case>
    Then the resolved stock conversion or raycast result matches <case>

    Examples:
      | case                          |
      | rel-box-to-all-modes          |
      | fixed-cyl-to-all-modes        |
      | ray-intersect-box-and-cyl     |
      | ray-intersect-tilted-stock    |
      | rotary-stock-radius-probe     |

  Scenario Outline: Boundary previews, avoid-region axial bands, and fixture rapid routing for <case>
    Given a boundary preview or avoidance routing case for <case>
    When I compute the boundary preview or avoidance routing for <case>
    Then the boundary preview or avoidance routing result satisfies <case>

    Examples:
      | case                             |
      | facing-and-pocket-preview        |
      | surface-and-rotary-preview       |
      | avoid-region-2d-and-fixtures     |
      | avoid-axial-bands-rotary         |
      | fixture-rapid-lift-routing       |
