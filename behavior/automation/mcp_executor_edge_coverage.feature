@automation
Feature: Local Automation Setup Configuration, Workholding Catalog, Parametric Sketches, Library Profiles, Backplot Verification, and Stock Simulation Probes
  As a CNC Machinist
  I want local automation to configure 4th-axis rotary setups and part poses, place standard workholding fixtures with geometric telemetry, run workholding wizards with jaw mesh export, author parametric sketch entities, manage tool and machine and post profiles, verify multi-tool external G-code across stock shapes, and run stock simulation probes
  So that automated machining workflows cover the full shop-floor job setup and verification lifecycle safely

  Scenario: Local automation configures 4th-axis rotary kinematics and cylindrical stock
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation setup pose rotary-cylinder
    Then local automation confirms setup pose rotary-cylinder

  Scenario: Local automation configures stock-box and model-box work coordinate datums
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation setup pose wcs-datums
    Then local automation confirms setup pose wcs-datums

  Scenario: Local automation configures rigid setup model and per-part poses
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation setup pose rigid-poses
    Then local automation confirms setup pose rigid-poses

  Scenario: Local automation rejects an invalid rotary axis identifier
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation setup pose invalid-rotary-axis
    Then local automation confirms setup pose invalid-rotary-axis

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
    When I submit invalid-workholding-fixture through local automation
    Then local automation returns a structured error for invalid-workholding-fixture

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
    When I submit unknown-workholding-wizard through local automation
    Then local automation returns a structured error for unknown-workholding-wizard

  Scenario: Local automation authors parametric sketch primitives and inspects closed regions
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I author parametric sketch primitives through local automation
    Then local automation reports all 8 authored sketch entities
    And local automation reports at least 1 closed sketch region

  Scenario: Local automation translates an entity in an existing parametric sketch
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a two-entity parametric sketch exists in the project
    When I run automation sketch edit translate-circle
    Then local automation confirms sketch edit translate-circle

  Scenario: Local automation toggles construction mode on a parametric sketch entity
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a two-entity parametric sketch exists in the project
    When I run automation sketch edit set-construction
    Then local automation confirms sketch edit set-construction

  Scenario: Local automation extracts machining features from an existing parametric sketch
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a two-entity parametric sketch exists in the project
    When I run automation sketch edit extract-features
    Then local automation confirms sketch edit extract-features

  Scenario: Local automation removes an entity from an existing parametric sketch
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a two-entity parametric sketch exists in the project
    When I run automation sketch edit remove-circle
    Then local automation confirms sketch edit remove-circle

  Scenario: Local automation removes an existing parametric sketch from the project
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a two-entity parametric sketch exists in the project
    When I run automation sketch edit remove-sketch
    Then local automation confirms sketch edit remove-sketch

  Scenario: Local automation registers specialty cutters in project and global libraries
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add specialty cutters through local automation
    Then all 5 specialty cutters and global cutter inspection persist

  Scenario: Local automation edits a project cutter and attaches a material cutting preset
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I edit the project cutter through local automation
    Then the edited project cutter name and stickout persist in local automation

  Scenario: Local automation clones a custom machine profile into the catalog
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run custom machine profile clone through local automation
    Then local automation confirms custom machine profile clone

  Scenario: Local automation edits an existing custom machine profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom machine profile exists in the automation config directory
    When I run custom machine profile edit through local automation
    Then local automation confirms custom machine profile edit

  Scenario: Local automation exports an existing custom machine profile to disk
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom machine profile exists in the automation config directory
    When I run custom machine profile export through local automation
    Then local automation confirms custom machine profile export

  Scenario: Local automation deletes an existing custom machine profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom machine profile exists in the automation config directory
    When I run custom machine profile delete through local automation
    Then local automation confirms custom machine profile delete

  Scenario: Local automation imports an exported custom machine profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And an exported custom machine profile file exists on disk
    When I run custom machine profile import through local automation
    Then local automation confirms custom machine profile import

  Scenario: Local automation clones a custom post profile into the catalog
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run custom post profile clone through local automation
    Then local automation confirms custom post profile clone

  Scenario: Local automation edits an existing custom post profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom post profile exists in the automation config directory
    When I run custom post profile edit through local automation
    Then local automation confirms custom post profile edit

  Scenario: Local automation exports an existing custom post profile to disk
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom post profile exists in the automation config directory
    When I run custom post profile export through local automation
    Then local automation confirms custom post profile export

  Scenario: Local automation deletes an existing custom post profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom post profile exists in the automation config directory
    When I run custom post profile delete through local automation
    Then local automation confirms custom post profile delete

  Scenario: Local automation imports an exported custom post profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And an exported custom post profile file exists on disk
    When I run custom post profile import through local automation
    Then local automation confirms custom post profile import

  Scenario: Local automation rejects direct edits to a built-in machine profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I attempt to edit a built-in machine profile through local automation
    Then local automation refuses the built-in machine profile edit

  Scenario: Local automation rejects direct edits to a built-in post profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I attempt to edit a built-in post profile through local automation
    Then local automation refuses the built-in post profile edit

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
    When I submit invalid-backplot-stock through local automation
    Then local automation returns a structured error for invalid-backplot-stock

  Scenario: Local automation evaluates stock simulation ray probes and smooth preview metrics
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    When I run automation simulation ray-probes-and-smooth
    Then local automation confirms simulation ray-probes-and-smooth

  Scenario: Local automation verifies holding-tab bridges on a tabbed contour operation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    And triangular holding tabs shorter than the part height
    When I run automation simulation holding-tab-bridges
    Then local automation confirms simulation holding-tab-bridges

  Scenario: Local automation exports machined stock as a binary STL mesh with positive triangles
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    When I run automation simulation export-stock-stl
    Then local automation confirms simulation export-stock-stl
