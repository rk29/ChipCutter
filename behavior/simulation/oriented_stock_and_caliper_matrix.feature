@simulation @measurement
Feature: Oriented and Cylindrical Stock Geometries, Oblique 3+1 Carryover, and Full Stock Caliper Matrix
  As a CNC Machinist
  I want oriented box, oriented cylinder, and X/Y/Z cylindrical stock blanks, non-cardinal 45-degree oblique 3+1 stock carryover, and full-matrix point, ray, groove-section, and rotary axial stock caliper probes to evaluate hits, misses, and engine rejections consistently
  So that angled setups, round bar stock, and post-simulation measurements work predictably across every stock engine

  Scenario Outline: Simulating <stock_shape> stock with the <engine> engine removes material with finite volume metrology
    Given a stock-geometry test project with <stock_shape> stock and <engine> engine
    When I run stock simulation
    Then stock simulation reports positive material removal and zero critical errors
    And stock simulation reports finite remaining-stock volume, removed volume, and surface deviation metrology

    Examples:
      | stock_shape       | engine        |
      | oriented-box      | top-down-25d  |
      | oriented-box      | volumetric-3d |
      | oriented-cylinder | top-down-25d  |
      | oriented-cylinder | volumetric-3d |
      | cylinder-x        | top-down-25d  |
      | cylinder-x        | volumetric-3d |
      | cylinder-y        | top-down-25d  |
      | cylinder-y        | volumetric-3d |
      | cylinder-z        | top-down-25d  |
      | cylinder-z        | volumetric-3d |

  Scenario: Non-cardinal 45-degree oblique 3+1 carryover transfers volumetric stock onto an angled setup face
    Given an oblique 45-degree 3+1 multi-setup project with volumetric carryover
    When I run multi-setup stock simulation with oblique 3+1 carryover
    Then the oblique 45-degree setup reports carried-over volumetric removal below the setup 1 remaining volume

  Scenario Outline: Stock caliper <probe> probe on <engine> simulated stock reports the expected hit and measurement state
    Given a simulated <engine> caliper fixture for <probe>
    When I execute the <probe> stock caliper matrix probe
    Then the <probe> stock caliper matrix result satisfies its expected hit and measurement bounds

    Examples:
      | probe           | engine        |
      | point-hit       | volumetric-3d |
      | point-hit       | rotary-4-axis |
      | point-miss      | top-down-25d  |
      | point-miss      | volumetric-3d |
      | point-miss      | rotary-4-axis |
      | oblique-ray-hit | top-down-25d  |
      | oblique-ray-hit | volumetric-3d |
      | rotary-ray-hit  | rotary-4-axis |
      | groove-hit      | volumetric-3d |
      | x-axis-ray-hit  | volumetric-3d |
      | y-axis-ray-hit  | volumetric-3d |
      | ray-miss        | top-down-25d  |
      | ray-miss        | volumetric-3d |
      | ray-miss        | rotary-4-axis |

  Scenario Outline: Invalid or engine-unsupported stock caliper <fault> probe is rejected with a caliper error
    Given a simulated caliper fixture prepared for the <fault> rejection check
    When I submit the <fault> stock caliper matrix fault query
    Then the stock caliper matrix fault query is rejected with a <fault> error

    Examples:
      | fault                       |
      | groove-on-cylindrical       |
      | rotary-zones-on-heightfield |
      | rotary-zones-on-tridexel    |
      | groove-zero-length          |
      | groove-miss-stock           |
      | rotary-zones-empty          |
      | rotary-zones-inverted       |
