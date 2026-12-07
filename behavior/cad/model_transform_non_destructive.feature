@cad @transform
Feature: Non-Destructive Model Orientation, Scaling, and Placement Transforms
  As a CNC Machinist
  I want to apply orientation, uniform scaling, and placement transforms without modifying source files on disk
  So that I can position and scale imported parts safely and reject invalid scale factors

  Scenario: Applying non-destructive orientation, uniform scaling, and placement transforms updates imported part bounds without modifying the source file on disk
    Given a CAD model file saved on disk with generated dimensions
    When I load the model with a non-destructive orientation, uniform scale, and placement transform
    Then the imported model bounds match the generated dimensions within geometric tolerance
    And the source CAD file on disk remains byte-for-byte unchanged

  Scenario: Applying a non-positive model scale factor is rejected with a clear validation error
    Given a CAD model file saved on disk with generated dimensions
    When I attempt to apply a non-positive model scale factor
    Then project validation reports a validation error
