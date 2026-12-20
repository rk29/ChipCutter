@automation
Feature: Local Automation Setup Configuration, Workholding Catalog, Parametric Sketches, Library Profiles, Backplot Verification, and Stock Simulation Probes
  As a CNC Machinist
  I want local automation to configure 4th-axis rotary setups and part poses, place standard workholding fixtures with geometric telemetry, run workholding wizards with jaw mesh export, author parametric sketch entities, manage tool and machine and post profiles, verify multi-tool external G-code across stock shapes, and run stock simulation probes
  So that automated machining workflows cover the full shop-floor job setup and verification lifecycle safely

  Scenario: Local automation configures 4th-axis rotary kinematics and cylindrical stock
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I configure a 4th-axis B-axis rotary setup with cylindrical stock through local automation
    Then setup inspection reports rotary mode enabled on the Y axis and cylindrical stock bounds

  Scenario: Local automation configures stock-box and model-box work coordinate datums
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I configure stock-box and model-box WCS datums through local automation
    Then local automation applies both work coordinate datum modes

  Scenario: Local automation configures rigid setup model and per-part poses
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I configure rigid setup model and per-part poses through local automation
    Then local automation reports an updated model transform and at least 1 part placement

  Scenario: Local automation rejects an invalid rotary axis identifier
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit an invalid rotary axis identifier through local automation
    Then local automation returns a structured error for the invalid rotary axis

  Scenario Outline: Local automation places a standard workholding fixture with geometric telemetry
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I place a <fixture> fixture through local automation
    Then local automation lists the placed <fixture> fixture with geometric telemetry

    Examples:
      | fixture                           |
      | low-profile-vise                  |
      | v-block-pair                      |
      | metric-parallels                  |
      | setup-block-pair                  |
      | fixture-plate-with-pins-and-clamp |
      | four-jaw-rotary-chuck             |

  Scenario: Local automation rejects invalid workholding fixture dimensions
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit an invalid workholding fixture configuration through local automation
    Then local automation returns a structured error for the invalid workholding fixture

  Scenario Outline: Local automation runs a workholding wizard and creates the secondary setup
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    When I run the <wizard> workholding wizard through local automation
    Then the <wizard> workholding wizard creates a second setup with verified geometry and exports

    Examples:
      | wizard             |
      | flip-jig           |
      | fixture-plate-flip |
      | soft-jaws          |

  Scenario: Local automation rejects an unknown workholding wizard identifier
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    When I submit an unknown workholding wizard identifier through local automation
    Then local automation returns a structured error for the unknown workholding wizard

  Scenario: Local automation authors parametric sketch primitives and inspects closed regions
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I author parametric sketch primitives and rebuild regions through local automation
    Then local automation reports all 8 authored sketch entities and at least 1 closed region

  Scenario: Local automation edits, toggles construction mode on, and removes a sketch entity
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I translate, toggle construction mode on, and remove a sketch entity through local automation
    Then the edited entity moves, toggles construction state, and is removed from the sketch

  Scenario: Local automation adds and edits specialty cutters in project and global libraries
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add and edit specialty cutters through local automation
    Then all 5 specialty cutters, global cutter inspection, duplicate, and material preset persist

  Scenario: Local automation clones, edits, exports, deletes, and re-imports a custom machine profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I clone, edit, and round-trip a custom machine profile through local automation
    Then the custom machine profile updates and re-imports under the target ID

  Scenario: Local automation clones, edits, exports, deletes, and re-imports a custom post profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I clone, edit, and round-trip a custom post profile through local automation
    Then the custom post profile updates and re-imports with a non-empty ID

  Scenario: Local automation rejects direct edits to built-in machine and post profiles
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I attempt to edit built-in machine and post profiles through local automation
    Then local automation refuses direct edits to both built-in machine and post profiles

  Scenario Outline: Local automation verifies external G-code across stock definitions and exports stock STL
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I verify an external G-code program with <stock> stock through local automation
    Then local automation passes backplot verification for <stock> stock and exports a non-empty stock STL

    Examples:
      | stock           |
      | explicit-box    |
      | centered-box    |
      | cylindrical-bar |

  Scenario: Local automation rejects invalid external G-code backplot inputs
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit an invalid stock mode to G-code backplot verification through local automation
    Then local automation returns a structured error for the invalid backplot stock mode

  Scenario: Local automation evaluates stock simulation ray probes and smooth preview metrics
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    When I run stock simulation with ray probes and smooth preview through local automation
    Then local automation reports non-empty ray-probe spans and smooth preview metrics

  Scenario: Local automation verifies holding-tab bridges on a tabbed contour operation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    And triangular holding tabs shorter than the part height
    When I run holding-tab bridge verification through local automation
    Then local automation reports at least 1 verified holding tab with passing bridge checks

  Scenario: Local automation exports machined stock as a binary STL mesh with positive triangles
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    When I export the simulated stock mesh and report through local automation
    Then local automation writes the stock STL file with positive triangle count and a report file
